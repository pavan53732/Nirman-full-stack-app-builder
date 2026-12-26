using System.Text.Json;
using Nirman.App.Presentation;
using Nirman.Ipc;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The typed client transport: every one of the thirty-five canonical command kinds
/// builds an envelope that carries the full registry contract, an unavailable
/// command is refused honestly instead of being sent, and each payload names the
/// fields its handler reads.
/// </summary>
public sealed class SupervisorCommandEnvelopeTests
{
    private static readonly SupervisorClientIdentity Identity = new()
    {
        InstallationId = "install-1",
        UserScope = "user-S-1-5-21-1",
        UiInstanceId = "ui-instance-1",
    };

    [Fact]
    public void Every_canonical_command_kind_builds_an_envelope_from_its_registry_entry()
    {
        Assert.Equal(35, CommandRegistry.All.Count);

        foreach (var spec in CommandRegistry.All)
        {
            var draft = SupervisorCommandEnvelopes.Create(
                Identity,
                spec.Kind,
                "proj-1",
                JsonSerializer.SerializeToElement(new { }),
                idempotencyKey: "key-" + spec.Kind);

            // All fourteen canonical §76.1 fields travel with the envelope.
            Assert.Same(spec, draft.Spec);
            Assert.False(string.IsNullOrEmpty(draft.Spec.RequestSchemaRef));
            Assert.False(string.IsNullOrEmpty(draft.Spec.ResponseSchemaRef));
            Assert.False(string.IsNullOrEmpty(draft.Spec.RequiredAuthority));
            Assert.False(string.IsNullOrEmpty(draft.Spec.RequiredCapability));
            Assert.Equal("PROJECT", draft.Spec.ProjectScope);
            Assert.False(string.IsNullOrEmpty(draft.Spec.IdempotencyPolicy));
            Assert.False(string.IsNullOrEmpty(draft.Spec.TimeoutPolicy));
            Assert.False(string.IsNullOrEmpty(draft.Spec.CancellationPolicy));
            Assert.NotEmpty(draft.Spec.EmittedEventTypes);
            Assert.False(string.IsNullOrEmpty(draft.Spec.ProjectionEffects));
            Assert.NotEmpty(draft.Spec.ErrorCodes);
            Assert.NotNull(draft.Spec.SensitiveFields);

            var envelope = draft.Envelope;
            Assert.Equal(IpcContract.SchemaVersion, envelope.SchemaVersion);
            Assert.Equal("install-1", envelope.InstallationId);
            Assert.Equal("user-S-1-5-21-1", envelope.UserScope);
            Assert.Equal("proj-1", envelope.ProjectScope);
            Assert.Equal(spec.Kind, envelope.CommandKind);
            Assert.False(string.IsNullOrWhiteSpace(envelope.CorrelationId));
            Assert.Null(envelope.CausationId);
            Assert.Equal(SupervisorCommandEnvelopes.SensitiveFieldPolicy, envelope.SensitiveFieldPolicy);
            Assert.True(envelope.TryCheckSchemaVersion(out _));
            Assert.True(envelope.TryCheckCommandKind(out var checkedSpec, out _));
            Assert.Equal(spec.Kind, checkedSpec!.Kind);
        }
    }

    [Fact]
    public void A_command_that_requires_an_idempotency_key_refuses_a_missing_one()
    {
        Assert.Throws<ArgumentException>(() => SupervisorCommandEnvelopes.Create(
            Identity,
            "task.start",
            "proj-1",
            JsonSerializer.SerializeToElement(new { goal = "build it" })));

        Assert.Throws<ArgumentException>(() => SupervisorCommandEnvelopes.Create(
            Identity,
            "provider.execute",
            "proj-1",
            JsonSerializer.SerializeToElement(new { }),
            idempotencyKey: "  "));
    }

    [Fact]
    public void A_command_with_an_optional_key_accepts_none()
    {
        var draft = SupervisorCommandEnvelopes.Create(
            Identity,
            "project.open",
            "proj-1",
            JsonSerializer.SerializeToElement(new { }));

        Assert.False(draft.RequiresIdempotencyKey);
        Assert.Null(draft.Envelope.IdempotencyKey);
    }

    [Fact]
    public void The_registry_policy_decides_whether_a_key_is_required()
    {
        foreach (var spec in CommandRegistry.All)
        {
            var required = string.Equals(spec.IdempotencyPolicy, "REQUIRES_IDEMPOTENCY_KEY", StringComparison.Ordinal);
            var draft = SupervisorCommandEnvelopes.Create(
                Identity,
                spec.Kind,
                "proj-1",
                JsonSerializer.SerializeToElement(new { }),
                idempotencyKey: required ? "key" : null);

            Assert.Equal(required, draft.RequiresIdempotencyKey);
            Assert.Equal(required, draft.Envelope.IdempotencyKey is not null);
        }
    }

    [Fact]
    public void An_unregistered_command_kind_is_refused()
    {
        Assert.Throws<ArgumentException>(() => SupervisorCommandEnvelopes.Create(
            Identity,
            "made.up",
            "proj-1",
            JsonSerializer.SerializeToElement(new { })));
    }

    [Fact]
    public void A_lifecycle_alias_resolves_to_its_canonical_kind()
    {
        var draft = SupervisorCommandEnvelopes.Create(
            Identity,
            "PauseTask",
            "proj-1",
            JsonSerializer.SerializeToElement(new { taskId = "task-1" }),
            idempotencyKey: "key");

        Assert.Equal("task.pause", draft.CommandKind);
    }

    [Fact]
    public void The_per_command_sensitive_fields_are_the_registry_fields()
    {
        var settings = SupervisorCommandEnvelopes.Create(
            Identity,
            "settings.update_provider",
            "proj-1",
            JsonSerializer.SerializeToElement(new { }),
            idempotencyKey: "key");
        var open = SupervisorCommandEnvelopes.Create(
            Identity,
            "project.open",
            "proj-1",
            JsonSerializer.SerializeToElement(new { }));

        Assert.Equal(
            CommandRegistry.Resolve("settings.update_provider")!.SensitiveFields,
            settings.SensitiveFields);
        Assert.True(settings.IsSensitivePayloadField("credentialReference"));
        Assert.True(settings.IsSensitivePayloadField("baseUrl"));
        Assert.False(settings.IsSensitivePayloadField("displayName"));
        Assert.Empty(open.SensitiveFields);
        Assert.False(open.IsSensitivePayloadField(null));
    }

    [Fact]
    public void Correlation_causation_and_revision_travel_on_the_envelope()
    {
        var draft = SupervisorCommandEnvelopes.Create(
            Identity,
            "artifact.build",
            "proj-1",
            JsonSerializer.SerializeToElement(new { }),
            idempotencyKey: "key",
            causationId: "event-42",
            correlationId: "corr-fixed",
            expectedProjectionRevision: 9);

        Assert.Equal("corr-fixed", draft.Envelope.CorrelationId);
        Assert.Equal("event-42", draft.Envelope.CausationId);
        Assert.Equal(9UL, draft.Envelope.ExpectedProjectionRevision);
    }

    [Fact]
    public void A_generated_idempotency_key_names_its_command()
    {
        var key = SupervisorCommandEnvelopes.NewIdempotencyKey("artifact.build");

        Assert.StartsWith("artifact.build-", key, StringComparison.Ordinal);
        Assert.NotEqual(key, SupervisorCommandEnvelopes.NewIdempotencyKey("artifact.build"));
    }

    [Fact]
    public void Availability_names_exactly_the_served_and_unserved_kinds()
    {
        Assert.Equal(35, CommandAvailabilityCatalog.All.Count);
        Assert.Equal(
            CommandRegistry.All.Select(spec => spec.Kind),
            CommandAvailabilityCatalog.All.Select(entry => entry.CommandKind));

        foreach (var entry in CommandAvailabilityCatalog.All)
        {
            if (entry.IsServable)
            {
                Assert.Null(entry.Reason);
                Assert.NotEqual("none", entry.Handler);
            }
            else
            {
                Assert.False(string.IsNullOrWhiteSpace(entry.Reason));
                Assert.Equal(entry.Reason, entry.Description);
            }
        }

        Assert.Equal(35, CommandAvailabilityCatalog.ServedCount + CommandAvailabilityCatalog.UnavailableCount);
        Assert.Equal(CommandAvailabilityCatalog.ServedCount, CommandAvailabilityCatalog.All.Count(e => e.IsServable));
    }

    [Theory]
    [InlineData("project.open", true)]
    [InlineData("connection.reconnect", true)]
    [InlineData("task.start", true)]
    [InlineData("PauseTask", true)]
    [InlineData("validation.run", true)]
    [InlineData("artifact.build", true)]
    [InlineData("worker.task.claim", true)]
    [InlineData("android.toolchain.preflight", true)]
    [InlineData("android.synthesis.build", true)]
    [InlineData("decision.resolve", true)]
    [InlineData("preview.start", true)]
    [InlineData("preview.stop", true)]
    [InlineData("preview.promote", true)]
    [InlineData("worker.handoff.submit", true)]
    [InlineData("worker.handoff.acknowledge", true)]
    [InlineData("worker.reconcile", true)]
    [InlineData("worker.step", true)]
    [InlineData("conversation.continue", false)]
    [InlineData("task.submit_instruction", false)]
    [InlineData("made.up", false)]
    public void A_command_is_servable_only_when_the_supervisor_has_a_handler(string kind, bool expected)
    {
        Assert.Equal(expected, CommandAvailabilityCatalog.IsServable(kind));
        Assert.Equal(expected, CommandAvailabilityCatalog.Resolve(kind)?.IsServable ?? false);
    }

    [Fact]
    public void The_availability_split_matches_the_supervisors_disposition()
    {
        // crates/nirman-supervisor/src/orchestration.rs serves every kind except
        // the two the Rust registry-coverage test names as unavailable.
        Assert.Equal(33, CommandAvailabilityCatalog.ServedCount);
        Assert.Equal(2, CommandAvailabilityCatalog.UnavailableCount);
        Assert.Equal(
            new[] { "conversation.continue", "task.submit_instruction" },
            CommandAvailabilityCatalog.All
                .Where(entry => !entry.IsServable)
                .Select(entry => entry.CommandKind));
    }

    [Fact]
    public void A_served_command_names_the_supervisors_handler()
    {
        Assert.Equal("approval store", CommandAvailabilityCatalog.Resolve("decision.resolve")!.Handler);
        Assert.Equal("preview coordinator", CommandAvailabilityCatalog.Resolve("preview.start")!.Handler);
        Assert.Equal("preview promotion gate", CommandAvailabilityCatalog.Resolve("preview.promote")!.Handler);
        Assert.Equal("task scheduler", CommandAvailabilityCatalog.Resolve("worker.reconcile")!.Handler);
        Assert.Equal("worker runtime", CommandAvailabilityCatalog.Resolve("worker.step")!.Handler);
        Assert.Equal("android workflow", CommandAvailabilityCatalog.Resolve("android.synthesis.build")!.Handler);
        Assert.Equal("terminal supervisor", CommandAvailabilityCatalog.Resolve("terminal.open")!.Handler);
    }

    [Fact]
    public void An_unavailable_command_names_the_supervisors_reason()
    {
        var reason = CommandAvailabilityCatalog.UnavailableReason("conversation.continue");
        var instruction = CommandAvailabilityCatalog.UnavailableReason("task.submit_instruction");

        Assert.NotNull(reason);
        Assert.Contains("durable conversation store", reason, StringComparison.Ordinal);
        Assert.NotNull(instruction);
        Assert.Contains("task.start carries the goal", instruction, StringComparison.Ordinal);
        Assert.Null(CommandAvailabilityCatalog.UnavailableReason("preview.start"));
        Assert.Null(CommandAvailabilityCatalog.UnavailableReason("task.start"));
        Assert.Null(CommandAvailabilityCatalog.UnavailableReason("made.up"));
    }

    [Fact]
    public void Every_canonical_kind_is_grouped_into_one_command_surface()
    {
        Assert.Empty(CommandSurfaceCatalog.Validate());
        foreach (var entry in CommandAvailabilityCatalog.All)
        {
            Assert.NotNull(CommandSurfaceCatalog.ForCommand(entry.CommandKind));
        }
    }

    [Fact]
    public void A_task_start_payload_carries_the_goal_and_an_optional_task_id()
    {
        var payload = CommandPayloads.StartTask("build a notes app", "task-1");

        Assert.Equal("build a notes app", (string?)payload["goal"]);
        Assert.Equal("task-1", (string?)payload["taskId"]);
        Assert.Null(CommandPayloads.StartTask("build a notes app")["taskId"]);
    }

    [Fact]
    public void A_validation_payload_carries_each_argument_as_one_entry()
    {
        var payload = CommandPayloads.RunValidation("C:\\ws", "task-1", "gradlew.bat", ["assembleDebug", "-q"]);

        Assert.Equal("C:\\ws", (string?)payload["workspaceRoot"]);
        Assert.Equal("gradlew.bat", (string?)payload["program"]);
        var args = Assert.IsType<System.Text.Json.Nodes.JsonArray>(payload["args"]);
        Assert.Equal(new[] { "assembleDebug", "-q" }, args.Select(node => (string?)node));
    }

    [Fact]
    public void An_export_payload_carries_every_identity_the_supervisor_requires()
    {
        var request = new ArtifactExportRequest(
            "export-1",
            "artifact-1",
            "APK",
            new System.Text.Json.Nodes.JsonObject { ["profileId"] = "release" },
            "app/build/outputs/apk/release/app.apk",
            "C:\\Users\\pavan\\Desktop\\app.apk",
            "LOCAL_WINDOWS_FILESYSTEM",
            "sha256:abc",
            "rev-7",
            "checkpoint-3",
            "policy-1",
            "signing-1",
            "validation-1",
            "promotion-1",
            RiskClass: "ROUTINE");

        var payload = CommandPayloads.ExportArtifact(request);

        Assert.Equal("export-1", (string?)payload["exportId"]);
        Assert.Equal("APK", (string?)payload["artifactKind"]);
        Assert.Equal("ROUTINE", (string?)payload["riskClass"]);
        Assert.Equal("release", (string?)payload["packagingProfile"]!["profileId"]);
        Assert.Null(payload["inspection"]);
    }

    [Fact]
    public void A_provider_test_payload_never_carries_the_key_in_the_profile()
    {
        var profile = new System.Text.Json.Nodes.JsonObject
        {
            ["providerProfileId"] = "profile-1",
            ["apiKeySecretRef"] = "keychain:provider/profile-1",
        };

        var payload = CommandPayloads.TestProvider(profile, prompt: "ready");

        Assert.Equal("keychain:provider/profile-1", (string?)payload["profile"]!["apiKeySecretRef"]);
        Assert.Null(payload["profile"]!["apiKey"]);
        Assert.Equal("ready", (string?)payload["prompt"]);
    }

    [Fact]
    public void A_preflight_payload_marks_provisioning_explicitly()
    {
        var payload = CommandPayloads.PreflightAndroidToolchain(provision: false);

        Assert.False((bool?)payload["provision"]);
        Assert.Null(payload["windowsAccountSid"]);
    }
}
