using System.Text.Json;
using Nirman.App.Presentation;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// Provider reference safety, telemetry observability, and the bounded log:
/// raw key material never reaches the UI, AI usage stays telemetry with no
/// budget semantics, and the log cannot grow without limit.
/// </summary>
public sealed class ProviderTelemetryLogTests
{
    private static JsonElement Parse(string json)
    {
        using var document = JsonDocument.Parse(json);
        return document.RootElement.Clone();
    }

    private const string ValidProfile =
        """
        {
          "profileId": "profile-1",
          "displayName": "Work provider",
          "baseUrl": "https://api.example.com/v1?session=abc",
          "modelId": "model-a",
          "credentialReference": "keychain:provider/profile-1",
          "capabilities": ["chat", "vision", "chat"],
          "circuitState": "closed",
          "availability": "available"
        }
        """;

    [Fact]
    public void A_provider_profile_is_shown_by_reference_never_by_key()
    {
        var result = ProviderProfileProjection.Read(Parse(ValidProfile));

        Assert.True(result.IsValid);
        var profile = Assert.IsType<ProviderProfileReference>(result.Profile);
        Assert.Equal("CLOSED", profile.CircuitState);
        Assert.Equal("AVAILABLE", profile.Availability);
        Assert.Equal(new[] { "chat", "vision" }, profile.Capabilities);
        Assert.Equal("https://api.example.com/v1", profile.DisplayUrl);
        Assert.DoesNotContain("keychain:provider/profile-1", profile.CredentialSummary, StringComparison.Ordinal);
        Assert.Contains("never displayed", profile.CredentialSummary, StringComparison.Ordinal);
        Assert.True(profile.IsUsable);
    }

    [Fact]
    public void A_raw_key_in_the_credential_field_is_refused_without_echoing_it()
    {
        const string key = "sk-live-abcdefghijklmnopqrstuvwxyz";
        var json = ValidProfile.Replace(
            "keychain:provider/profile-1",
            key,
            StringComparison.Ordinal);

        var result = ProviderProfileProjection.Read(Parse(json));

        Assert.False(result.IsValid);
        Assert.All(result.Problems, problem => Assert.DoesNotContain(key, problem, StringComparison.Ordinal));
    }

    [Fact]
    public void A_base_url_with_embedded_credentials_is_refused()
    {
        Assert.False(ProviderProfileProjection.IsSafeBaseUrl("https://user:pass@api.example.com", out var problem));
        Assert.Contains("credentials", problem, StringComparison.Ordinal);
    }

    [Fact]
    public void A_non_http_base_url_is_refused()
    {
        Assert.False(ProviderProfileProjection.IsSafeBaseUrl("ftp://api.example.com", out _));
        Assert.False(ProviderProfileProjection.IsSafeBaseUrl("not a url", out _));
        Assert.False(ProviderProfileProjection.IsSafeBaseUrl(null, out _));
        Assert.True(ProviderProfileProjection.IsSafeBaseUrl("http://localhost:8080", out _));
    }

    [Fact]
    public void An_unknown_circuit_state_is_reported_not_guessed()
    {
        var result = ProviderProfileProjection.Read(
            Parse(ValidProfile.Replace("\"closed\"", "\"MELTED\"", StringComparison.Ordinal)));

        Assert.False(result.IsValid);
        Assert.Contains(result.Problems, problem => problem.Contains("MELTED", StringComparison.Ordinal));
    }

    [Fact]
    public void An_open_circuit_is_not_usable()
    {
        var profile = ProviderProfileProjection.Read(
            Parse(ValidProfile.Replace("\"closed\"", "\"OPEN\"", StringComparison.Ordinal))).Profile!;

        Assert.False(profile.IsUsable);
        Assert.Contains("OPEN", profile.StatusLine, StringComparison.Ordinal);
    }

    [Fact]
    public void Credential_references_are_accepted_only_as_opaque_references()
    {
        Assert.True(ProviderProfileProjection.IsCredentialReference("keychain:provider/1", out _));
        Assert.True(ProviderProfileProjection.IsCredentialReference(Guid.NewGuid().ToString("n"), out _));
        Assert.True(ProviderProfileProjection.IsCredentialReference(null, out _));
        Assert.False(ProviderProfileProjection.IsCredentialReference("two words", out _));
        Assert.False(ProviderProfileProjection.IsCredentialReference("plainopaquevalue", out _));
    }

    [Theory]
    [InlineData("sk-ant-api03-abcdefghijklmnop")]
    [InlineData("AIzaSyA1234567890abcdefghijklmnopq")]
    [InlineData("ghp_1234567890abcdefghijklmnopqrstuvwxyz")]
    [InlineData("api_key=abcdefgh12345678")]
    [InlineData("Authorization: Bearer abcdefgh12345678")]
    [InlineData("-----BEGIN RSA PRIVATE KEY-----")]
    public void Credential_shaped_text_is_detected(string text)
    {
        var match = SecretMaterialScanner.Find(text);

        Assert.NotNull(match);
        Assert.False(string.IsNullOrWhiteSpace(match.Kind));
        Assert.DoesNotContain(text, match.Kind, StringComparison.Ordinal);
    }

    [Fact]
    public void Artifact_hashes_and_ordinary_sentences_are_not_mistaken_for_secrets()
    {
        // A SHA-256 artifact digest is 64 hex characters and is not a secret.
        const string sha256 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

        Assert.Null(SecretMaterialScanner.Find(sha256));
        Assert.Null(SecretMaterialScanner.Find("The build produced app-debug.apk in 12 seconds."));
        Assert.Null(SecretMaterialScanner.Find(null));
        Assert.Null(SecretMaterialScanner.Find("   "));
    }

    [Fact]
    public void Telemetry_reads_flat_and_nested_usage_fields()
    {
        var flat = TelemetryProjection.Read(
            Parse("""{"elapsedMs":3725000,"turns":4,"providerRequests":7,"inputTokens":1200,"outputTokens":300,"activeWorkers":2,"lastCheckpointId":"cp-9","nextAction":"validate"}"""));
        Assert.Equal(3725000L, flat.ElapsedMilliseconds);
        Assert.Equal(4, flat.Turns);
        Assert.Equal(7, flat.ProviderRequests);
        Assert.Equal(1200L, flat.InputTokens);
        Assert.Equal(300L, flat.OutputTokens);
        Assert.Equal(2, flat.ActiveWorkers);
        Assert.Equal("cp-9", flat.LastCheckpointId);
        Assert.Equal("validate", flat.NextAction);
        Assert.False(flat.HasBlocker);

        var nested = TelemetryProjection.Read(Parse("""{"tokenUsage":{"input":10,"output":20}}"""));
        Assert.Equal(10L, nested.InputTokens);
        Assert.Equal(20L, nested.OutputTokens);
    }

    [Fact]
    public void Telemetry_never_turns_usage_into_a_budget_or_a_percentage()
    {
        var plain = TelemetryProjection.Read(Parse("""{"turns":3}"""));
        var withLimits = TelemetryProjection.Read(
            Parse("""{"turns":3,"tokenLimit":1000,"remainingTokens":10,"costBudgetUsd":5,"usagePercent":90,"contextWindowRemaining":2}"""));

        Assert.Equal(plain, withLimits);
        Assert.All(withLimits.ToRows(), row =>
        {
            Assert.DoesNotContain("limit", row.Label, StringComparison.OrdinalIgnoreCase);
            Assert.DoesNotContain("remaining", row.Label, StringComparison.OrdinalIgnoreCase);
            Assert.DoesNotContain("budget", row.Label, StringComparison.OrdinalIgnoreCase);
            Assert.DoesNotContain("percent", row.Label, StringComparison.OrdinalIgnoreCase);
            Assert.DoesNotContain("%", row.Value, StringComparison.Ordinal);
        });
    }

    [Fact]
    public void Missing_telemetry_fields_stay_unreported_instead_of_defaulting_to_zero()
    {
        var telemetry = TelemetryProjection.Read(Parse("{}"));

        Assert.Null(telemetry.Turns);
        Assert.Null(telemetry.ProviderRequests);
        Assert.Null(telemetry.ElapsedMilliseconds);
        Assert.Empty(telemetry.ToRows());
    }

    [Fact]
    public void A_blocker_is_shown_as_warning_telemetry()
    {
        var telemetry = TelemetryProjection.Read(
            Parse("""{"currentBlocker":"emulator unavailable","nextAction":"wait for device"}"""));

        Assert.True(telemetry.HasBlocker);
        var blocker = Assert.Single(telemetry.ToRows(), row => row.Label == "Current blocker");
        Assert.Equal(PresentationSeverity.Warning, blocker.Severity);
    }

    [Theory]
    [InlineData(0, "00s")]
    [InlineData(65_000, "01m 05s")]
    [InlineData(3_725_000, "1h 02m 05s")]
    [InlineData(-5_000, "00s")]
    public void Elapsed_time_is_formatted_compactly(long milliseconds, string expected)
    {
        Assert.Equal(expected, TelemetryProjection.FormatElapsed(TimeSpan.FromMilliseconds(milliseconds)));
    }

    [Fact]
    public void The_log_is_bounded_and_counts_what_it_dropped()
    {
        var log = new LogBuffer(2);

        log.Append("INFO", "ui", "first");
        log.Append("INFO", "ui", "second");
        log.Append("INFO", "ui", "third");

        Assert.Equal(2, log.Entries.Count);
        Assert.Equal(new[] { "second", "third" }, log.Entries.Select(entry => entry.Message));
        Assert.Equal(1UL, log.DroppedCount);
        Assert.Equal(new ulong[] { 1, 2 }, log.Entries.Select(entry => entry.Sequence));
    }

    [Fact]
    public void Log_levels_are_normalized_to_the_four_level_vocabulary()
    {
        Assert.Equal("WARNING", LogBuffer.NormalizeLevel("warn"));
        Assert.Equal("DEBUG", LogBuffer.NormalizeLevel("trace"));
        Assert.Equal("ERROR", LogBuffer.NormalizeLevel("fatal"));
        Assert.Equal("INFO", LogBuffer.NormalizeLevel("anything else"));
        Assert.Equal("INFO", LogBuffer.NormalizeLevel(null));
    }

    [Fact]
    public void Log_filtering_respects_the_minimum_level_and_the_text_query()
    {
        var log = new LogBuffer(10);
        log.Append("DEBUG", "graph", "node expanded");
        log.Append("INFO", "supervisor", "connected");
        log.Append("WARNING", "preview", "stale frame");
        log.Append("ERROR", "build", "Gradle failed");

        Assert.Equal(new[] { "stale frame", "Gradle failed" }, log.Filter("WARNING", null).Select(entry => entry.Message));
        Assert.Equal(new[] { "stale frame" }, log.Filter("WARNING", "FRAME").Select(entry => entry.Message));
        Assert.Equal(4, log.Filter(null, null).Count);
    }

    [Fact]
    public void Clearing_the_log_keeps_the_drop_count()
    {
        var log = new LogBuffer(1);
        log.Append("INFO", "a", "one");
        log.Append("INFO", "a", "two");
        Assert.Equal(1UL, log.DroppedCount);

        log.Clear();

        Assert.Empty(log.Entries);
        Assert.Equal(1UL, log.DroppedCount);
    }
}
