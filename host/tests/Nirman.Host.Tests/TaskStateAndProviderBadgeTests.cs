using System.Text.Json;
using Nirman.App.Presentation;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// Task-state severity and provider capability badges: a running task is
/// in-flight and never green, and every provider badge rests on a probe or an
/// explicit user override rather than on a provider name.
/// </summary>
public sealed class TaskStateAndProviderBadgeTests
{
    private static JsonElement Parse(string json)
    {
        using var document = JsonDocument.Parse(json);
        return document.RootElement.Clone();
    }

    [Fact]
    public void A_running_task_is_in_flight_and_never_success()
    {
        var running = TaskStateProjection.Project("RUNNING");

        Assert.Equal(PresentationSeverity.Information, running.Severity);
        Assert.NotEqual(PresentationSeverity.Success, running.Severity);
        Assert.True(running.IsActive);
        Assert.False(running.IsTerminal);
    }

    [Fact]
    public void Only_an_accepted_completion_is_success()
    {
        var successes = TaskStateProjection.CanonicalStates
            .Select(TaskStateProjection.Project)
            .Where(presentation => presentation.Severity == PresentationSeverity.Success)
            .Select(presentation => presentation.Token);

        Assert.Equal(new[] { "COMPLETED" }, successes);
    }

    [Fact]
    public void There_are_exactly_thirteen_capability_badges()
    {
        Assert.Equal(13, ProviderCapabilityBadges.Tokens.Count);
        Assert.Equal(13, ProviderCapabilityBadges.AllUnknown().Count);
        Assert.Equal(ProviderCapabilityBadges.Tokens, ProviderProfileProjection.CapabilityBadgeTokens);
        Assert.Equal(ProviderCapabilityBadges.Tokens, ProviderProfileDraft.CapabilityBadgeTokens);
    }

    [Fact]
    public void The_attention_reliability_tokens_are_the_domain_vocabulary()
    {
        Assert.Equal(new[] { "DECLARED", "PROBED", "LEARNED", "UNPROFILED" }, ProviderProfileDraft.AttentionProfileSources);
        Assert.Equal(new[] { "HIGH", "MEDIUM", "LOW" }, ProviderProfileDraft.AttentionConfidences);
        Assert.Equal(new[] { "LOW", "MEDIUM", "HIGH", "UNKNOWN" }, ProviderProfileDraft.DistractorSensitivities);
        Assert.Equal(new[] { "HEAD", "EARLY", "MIDDLE", "LATE", "TAIL" }, ProviderProfileDraft.PositionBuckets);
        Assert.Equal(new[] { "normal", "extended", "deep", "exhaustive" }, ProviderProfileDraft.ReasoningEffortLevels);
        Assert.Equal(new[] { "reported", "estimated", "unavailable" }, ProviderProfileDraft.ReasoningUsageSources);
        Assert.Equal(new[] { "text", "vision", "structured_output", "tool_calling", "reasoning" }, ProviderProfileDraft.CapabilityTokens);
    }

    [Fact]
    public void A_declared_capability_without_a_probe_is_not_confirmed()
    {
        var result = ProviderProfileProjection.ReadCapabilityBadges(Parse(
            """
            {
              "capabilities": ["text", "vision"],
              "attentionCapabilities": {"source": "UNPROFILED", "declaredContextTokens": 128000},
              "lastConnectionTest": null
            }
            """));

        Assert.Equal(13, result.Badges.Count);
        Assert.Equal(0, result.ConfirmedCount);
        Assert.Equal(ProviderCapabilityBadgeState.Unknown, Badge(result, ProviderCapabilityBadges.Text).State);
        Assert.Equal(ProviderCapabilityBadgeState.Unknown, Badge(result, ProviderCapabilityBadges.Vision).State);
        Assert.Equal(ProviderCapabilityBadgeState.Unknown, Badge(result, ProviderCapabilityBadges.ContextCapacity).State);
        Assert.Equal(ProviderCapabilityBadgeState.Unknown, Badge(result, ProviderCapabilityBadges.AttentionReliability).State);
    }

    [Fact]
    public void A_successful_connection_test_confirms_the_declared_capabilities()
    {
        var result = ProviderProfileProjection.ReadCapabilityBadges(Parse(
            """
            {
              "capabilities": ["text", "vision", "reasoning"],
              "reasoningCapabilityProfile": {"supportedEffortLevels": ["normal", "extended"], "reasoningUsage": "reported"},
              "attentionCapabilities": {"source": "PROBED", "declaredContextTokens": 200000, "reliableLiteralSpanTokens": 96000},
              "lastConnectionTest": {"testedAt": "2026-01-01T00:00:00Z", "passed": true}
            }
            """));

        Assert.Equal(ProviderCapabilityBadgeState.Confirmed, Badge(result, ProviderCapabilityBadges.Text).State);
        Assert.Equal(ProviderCapabilityBadgeState.Confirmed, Badge(result, ProviderCapabilityBadges.Vision).State);
        Assert.Equal(ProviderCapabilityBadgeState.Confirmed, Badge(result, ProviderCapabilityBadges.Reasoning).State);
        Assert.Equal(
            ProviderCapabilityBadgeState.Confirmed,
            Badge(result, ProviderCapabilityBadges.SupportedReasoningEffortLevels).State);
        Assert.Equal(
            ProviderCapabilityBadgeState.Confirmed,
            Badge(result, ProviderCapabilityBadges.ReasoningUsageReporting).State);
        Assert.Equal(
            ProviderCapabilityBadgeState.Confirmed,
            Badge(result, ProviderCapabilityBadges.ContextCapacity).State);
        Assert.Equal(
            ProviderCapabilityBadgeState.Confirmed,
            Badge(result, ProviderCapabilityBadges.AttentionReliability).State);
        Assert.Contains("96000", Badge(result, ProviderCapabilityBadges.AttentionReliability).Detail, StringComparison.Ordinal);
        Assert.Equal(ProviderCapabilityBadgeState.Unknown, Badge(result, ProviderCapabilityBadges.Streaming).State);
    }

    [Fact]
    public void An_explicit_user_override_is_shown_as_overridden()
    {
        var result = ProviderProfileProjection.ReadCapabilityBadges(Parse(
            """
            {
              "capabilities": ["text"],
              "capabilityOverrides": [{"capability": "streaming", "enabled": true}, {"capability": "text", "enabled": false}],
              "lastConnectionTest": null
            }
            """));

        Assert.Equal(
            ProviderCapabilityBadgeState.UserOverridden,
            Badge(result, ProviderCapabilityBadges.Streaming).State);
        Assert.Equal(
            ProviderCapabilityBadgeState.UserOverridden,
            Badge(result, ProviderCapabilityBadges.Text).State);
    }

    [Fact]
    public void An_unmeasured_attention_profile_is_not_confirmed_even_with_a_probe()
    {
        var result = ProviderProfileProjection.ReadCapabilityBadges(Parse(
            """
            {
              "capabilities": ["text"],
              "attentionCapabilities": {"source": "UNPROFILED"},
              "lastConnectionTest": {"testedAt": "2026-01-01T00:00:00Z", "passed": true}
            }
            """));

        Assert.Equal(
            ProviderCapabilityBadgeState.Unknown,
            Badge(result, ProviderCapabilityBadges.AttentionReliability).State);
    }

    [Fact]
    public void A_non_object_profile_yields_unknown_badges_and_a_problem()
    {
        using var document = JsonDocument.Parse("[]");

        var result = ProviderProfileProjection.ReadCapabilityBadges(document.RootElement);

        Assert.Equal(13, result.Badges.Count);
        Assert.All(result.Badges, badge => Assert.Equal(ProviderCapabilityBadgeState.Unknown, badge.State));
        Assert.NotEmpty(result.Problems);
    }

    [Fact]
    public void Every_badge_has_a_label_and_a_worded_state()
    {
        foreach (var badge in ProviderCapabilityBadges.AllUnknown())
        {
            Assert.DoesNotContain("Unknown capability", badge.Label, StringComparison.Ordinal);
            Assert.Contains(badge.Label, badge.TextLabel, StringComparison.Ordinal);
            Assert.Contains("Unknown", badge.TextLabel, StringComparison.Ordinal);
        }
    }

    private static ProviderCapabilityBadge Badge(ProviderCapabilityReadResult result, string token) =>
        Assert.Single(result.Badges, badge => string.Equals(badge.Token, token, StringComparison.Ordinal));
}
