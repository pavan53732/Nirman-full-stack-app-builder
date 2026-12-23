using System.Text.Json;
using Nirman.App.Presentation;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// Action Center presentation (build spec §4.6, §13.1): a card names its five
/// fields, never renders credential-shaped material, and resolves only from the
/// supervisor's committed projection.
/// </summary>
public sealed class ActionCenterProjectionTests
{
    private const string ValidCard =
        """
        {
          "operation": "artifact.build (assembleDebug)",
          "policyReason": "Builds in the approved workspace",
          "owningAuthority": "PolicyAuthority",
          "consequence": "Runs Gradle for the open project",
          "choices": ["allow", "DENY", "ALLOW"]
        }
        """;

    private static JsonElement Parse(string json)
    {
        using var document = JsonDocument.Parse(json);
        return document.RootElement.Clone();
    }

    private static ActionCenterCard Card(string id, string operation = "operation") => new(
        id,
        operation,
        "reason",
        "PolicyAuthority",
        "consequence",
        [ActionCenterCard.Allow, ActionCenterCard.Deny]);

    [Fact]
    public void A_complete_card_is_read_with_normalized_choices()
    {
        var result = ActionCenterProjection.Read(Parse(ValidCard), "card-1");

        Assert.True(result.IsValid);
        var card = Assert.IsType<ActionCenterCard>(result.Card);
        Assert.Equal(new[] { "ALLOW", "DENY" }, card.Choices);
        Assert.True(card.CanAllow);
        Assert.True(card.CanDeny);
        Assert.False(card.CanAsk);
    }

    [Fact]
    public void The_accessible_summary_names_all_five_fields_in_order()
    {
        var card = ActionCenterProjection.Read(Parse(ValidCard), "card-1").Card!;

        var summary = card.AccessibleSummary;
        var operation = summary.IndexOf("Operation:", StringComparison.Ordinal);
        var reason = summary.IndexOf("Policy reason:", StringComparison.Ordinal);
        var authority = summary.IndexOf("Owning authority:", StringComparison.Ordinal);
        var consequence = summary.IndexOf("Consequence:", StringComparison.Ordinal);
        var choices = summary.IndexOf("Choices:", StringComparison.Ordinal);

        Assert.True(operation >= 0 && operation < reason);
        Assert.True(reason < authority);
        Assert.True(authority < consequence);
        Assert.True(consequence < choices);
    }

    [Fact]
    public void A_card_missing_a_required_field_is_refused()
    {
        var result = ActionCenterProjection.Read(
            Parse("""{"operation":"op","policyReason":"why","consequence":"what","choices":["DENY"]}"""),
            "card-1");

        Assert.False(result.IsValid);
        Assert.Contains(result.Problems, problem => problem.Contains("owningAuthority", StringComparison.Ordinal));
    }

    [Fact]
    public void A_card_with_credential_shaped_text_is_refused_without_echoing_it()
    {
        const string key = "sk-live-abcdefghijklmnop";
        var result = ActionCenterProjection.Read(
            Parse(
                $$"""
                {
                  "operation": "use {{key}}",
                  "policyReason": "why",
                  "owningAuthority": "PolicyAuthority",
                  "consequence": "what",
                  "choices": ["ALLOW"]
                }
                """),
            "card-1");

        Assert.False(result.IsValid);
        Assert.All(result.Problems, problem => Assert.DoesNotContain(key, problem, StringComparison.Ordinal));
    }

    [Fact]
    public void An_unknown_choice_is_refused()
    {
        var result = ActionCenterProjection.Read(
            Parse(
                """
                {
                  "operation": "op",
                  "policyReason": "why",
                  "owningAuthority": "PolicyAuthority",
                  "consequence": "what",
                  "choices": ["ALLOW", "MAYBE"]
                }
                """),
            "card-1");

        Assert.False(result.IsValid);
        Assert.Contains(result.Problems, problem => problem.Contains("ALLOW, ASK, or DENY", StringComparison.Ordinal));
    }

    [Fact]
    public void An_older_projection_revision_is_ignored()
    {
        var current = new ActionCenterState(5, [Card("a")]);

        var next = ActionCenterProjection.Apply(current, 4, [Card("b")], out var problems);

        Assert.Same(current, next);
        Assert.Empty(problems);
    }

    [Fact]
    public void A_conflicting_projection_at_the_same_revision_keeps_the_displayed_list()
    {
        var current = new ActionCenterState(5, [Card("a")]);

        var next = ActionCenterProjection.Apply(current, 5, [Card("b")], out var problems);

        Assert.Same(current, next);
        Assert.Contains(problems, problem => problem.Contains("conflicting", StringComparison.OrdinalIgnoreCase));
    }

    [Fact]
    public void A_newer_projection_replaces_the_list_in_stable_order()
    {
        var current = new ActionCenterState(5, [Card("b")]);

        var next = ActionCenterProjection.Apply(current, 6, [Card("c"), Card("a")], out var problems);

        Assert.Empty(problems);
        Assert.Equal(6UL, next.ProjectionRevision);
        Assert.Equal(new[] { "a", "c" }, next.Cards.Select(card => card.CardId));
    }

    [Fact]
    public void Duplicate_card_identities_are_reported_and_the_first_is_kept()
    {
        var next = ActionCenterProjection.Apply(
            null,
            1,
            [Card("a", "first"), Card("a", "second")],
            out var problems);

        Assert.Single(next.Cards);
        Assert.Equal("first", next.Cards[0].Operation);
        Assert.Contains(problems, problem => problem.Contains("more than once", StringComparison.Ordinal));
    }

    [Fact]
    public void The_badge_count_is_also_stated_in_words()
    {
        Assert.Equal("0 decisions waiting", new ActionCenterState(1, []).BadgeLabel);
        Assert.Equal("1 decision waiting", new ActionCenterState(1, [Card("a")]).BadgeLabel);
        Assert.Equal("2 decisions waiting", new ActionCenterState(1, [Card("a"), Card("b")]).BadgeLabel);
    }

    [Fact]
    public void A_card_is_only_present_when_the_committed_projection_lists_it()
    {
        var state = new ActionCenterState(1, [Card("a")]);

        Assert.True(ActionCenterProjection.Contains(state, "a"));
        Assert.False(ActionCenterProjection.Contains(state, "b"));
        Assert.False(ActionCenterProjection.Contains(null, "a"));
    }
}
