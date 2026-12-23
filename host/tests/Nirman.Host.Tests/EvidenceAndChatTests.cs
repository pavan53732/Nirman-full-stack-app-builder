using System.Text.Json;
using Nirman.App.Presentation;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The evidence chain view (M19) and the chat projection reducer: a claim is
/// supported only by a complete, fresh, linked chain, and chat turns advance
/// only by durable sequence.
/// </summary>
public sealed class EvidenceAndChatTests
{
    private static EvidenceChainStep Step(
        EvidenceChainStage stage,
        string id,
        string? dependency,
        string freshness = "VERIFIED",
        string? invalidation = null) =>
        new(stage, id, $"summary of {id}", freshness, dependency is null ? [] : [dependency], invalidation);

    private static IReadOnlyList<EvidenceChainStep> CompleteChain() =>
    [
        Step(EvidenceChainStage.Observation, "obs-1", null),
        Step(EvidenceChainStage.EvidenceRecord, "ev-1", "obs-1"),
        Step(EvidenceChainStage.ValidationResult, "val-1", "ev-1"),
        Step(EvidenceChainStage.CertificationDecision, "cert-1", "val-1"),
        Step(EvidenceChainStage.CompletionDecision, "done-1", "cert-1"),
    ];

    [Fact]
    public void A_complete_fresh_linked_chain_supports_completion()
    {
        var view = EvidenceChainProjection.Build(CompleteChain());

        Assert.True(view.CanSupportCompletion);
        Assert.Null(view.BlockingReason);
        Assert.Empty(view.Problems);
        Assert.Equal(
            EvidenceChainProjection.OrderedStages,
            view.Steps.Select(step => step.Stage));
    }

    [Fact]
    public void A_chain_without_its_completion_decision_cannot_support_completion()
    {
        var view = EvidenceChainProjection.Build(CompleteChain().Take(4).ToList());

        Assert.False(view.CanSupportCompletion);
        Assert.Contains("CompletionDecision", view.BlockingReason!, StringComparison.Ordinal);
    }

    [Fact]
    public void A_stale_link_invalidates_every_downstream_claim()
    {
        var steps = CompleteChain().ToList();
        steps[2] = Step(EvidenceChainStage.ValidationResult, "val-1", "ev-1", freshness: "STALE");

        var view = EvidenceChainProjection.Build(steps);

        Assert.False(view.CanSupportCompletion);
        Assert.Contains("ValidationResult", view.BlockingReason!, StringComparison.Ordinal);
    }

    [Fact]
    public void An_invalidated_link_cannot_support_a_claim()
    {
        var steps = CompleteChain().ToList();
        steps[1] = Step(EvidenceChainStage.EvidenceRecord, "ev-1", "obs-1", invalidation: "source revision changed");

        var view = EvidenceChainProjection.Build(steps);

        Assert.False(view.CanSupportCompletion);
        Assert.Contains("source revision changed", view.BlockingReason!, StringComparison.Ordinal);
    }

    [Fact]
    public void An_unlinked_step_is_a_problem()
    {
        var steps = CompleteChain().ToList();
        steps[3] = Step(EvidenceChainStage.CertificationDecision, "cert-1", "some-other-record");

        var view = EvidenceChainProjection.Build(steps);

        Assert.False(view.CanSupportCompletion);
        Assert.Contains(view.Problems, problem => problem.Contains("not linked", StringComparison.Ordinal));
    }

    [Fact]
    public void An_unknown_freshness_token_is_not_fresh()
    {
        var steps = CompleteChain().ToList();
        steps[0] = Step(EvidenceChainStage.Observation, "obs-1", null, freshness: "SHINY");

        var view = EvidenceChainProjection.Build(steps);

        Assert.False(view.CanSupportCompletion);
    }

    [Fact]
    public void A_duplicate_stage_is_reported_and_the_first_is_kept()
    {
        var steps = CompleteChain().ToList();
        steps.Add(Step(EvidenceChainStage.Observation, "obs-2", null));

        var view = EvidenceChainProjection.Build(steps);

        Assert.Contains(view.Problems, problem => problem.Contains("more than one", StringComparison.Ordinal));
        Assert.Single(view.Steps, step => step.Stage == EvidenceChainStage.Observation);
        Assert.Equal("obs-1", view.Steps[0].Id);
    }

    [Fact]
    public void Reading_a_projected_chain_skips_unknown_stages()
    {
        using var document = JsonDocument.Parse(
            """
            [
              {"stage":"OBSERVATION","id":"obs-1","summary":"seen","freshness":"VERIFIED","dependencies":[]},
              {"stage":"VIBES","id":"v-1","summary":"?","freshness":"VERIFIED","dependencies":[]},
              {"stage":"EVIDENCE_RECORD","id":"ev-1","summary":"stored","freshness":"VERIFIED","dependencies":["obs-1"]}
            ]
            """);

        var steps = EvidenceChainProjection.Read(document.RootElement, out var problems);

        Assert.Equal(2, steps.Count);
        Assert.Contains(problems, problem => problem.Contains("VIBES", StringComparison.Ordinal));
    }

    [Fact]
    public void A_chat_turn_advances_only_by_durable_sequence()
    {
        var chat = new ChatTranscript();

        Assert.Equal(ChatApplyOutcome.Applied, chat.Apply(Turn("a", 1, "hello")));
        Assert.Equal(ChatApplyOutcome.Applied, chat.Apply(Turn("b", 2, "hi")));

        Assert.Equal(2UL, chat.LastSequence);
        Assert.Equal(new[] { "hello", "hi" }, chat.Turns.Select(turn => turn.Text));
    }

    [Fact]
    public void A_gap_buffers_turns_and_flushes_them_in_order_when_filled()
    {
        var chat = new ChatTranscript();

        Assert.Equal(ChatApplyOutcome.Applied, chat.Apply(Turn("a", 1, "one")));
        Assert.Equal(ChatApplyOutcome.Buffered, chat.Apply(Turn("c", 3, "three")));
        Assert.Single(chat.Pending);

        Assert.Equal(ChatApplyOutcome.Applied, chat.Apply(Turn("b", 2, "two")));

        Assert.Empty(chat.Pending);
        Assert.Equal(new[] { "one", "two", "three" }, chat.Turns.Select(turn => turn.Text));
        Assert.Equal(3UL, chat.LastSequence);
    }

    [Fact]
    public void An_exact_duplicate_is_idempotent()
    {
        var chat = new ChatTranscript();
        chat.Apply(Turn("a", 1, "hello"));

        Assert.Equal(ChatApplyOutcome.Duplicate, chat.Apply(Turn("a", 1, "hello")));
        Assert.Single(chat.Turns);
    }

    [Fact]
    public void A_conflicting_duplicate_never_overwrites_the_displayed_turn()
    {
        var chat = new ChatTranscript();
        chat.Apply(Turn("a", 1, "hello"));

        Assert.Equal(ChatApplyOutcome.Quarantined, chat.Apply(Turn("a", 1, "different")));

        Assert.Equal("hello", Assert.Single(chat.Turns).Text);
        Assert.Contains(chat.Problems, problem => problem.Contains("conflicts", StringComparison.Ordinal));
    }

    [Fact]
    public void A_conflicting_buffered_turn_is_quarantined()
    {
        var chat = new ChatTranscript();
        chat.Apply(Turn("a", 1, "one"));
        chat.Apply(Turn("c", 3, "first"));

        Assert.Equal(ChatApplyOutcome.Quarantined, chat.Apply(Turn("c", 3, "second")));
        Assert.Single(chat.Pending);
        Assert.Equal("first", chat.Pending[0].Text);
    }

    [Fact]
    public void A_snapshot_cutover_replaces_the_transcript_and_clears_pending_turns()
    {
        var chat = new ChatTranscript();
        chat.Apply(Turn("a", 1, "one"));
        chat.Apply(Turn("c", 3, "held"));

        chat.Reset(2, [Turn("a", 1, "one"), Turn("b", 2, "two")]);

        Assert.Equal(2UL, chat.LastSequence);
        Assert.Empty(chat.Pending);
        Assert.Equal(new[] { "one", "two" }, chat.Turns.Select(turn => turn.Text));
        Assert.Equal(ChatApplyOutcome.Applied, chat.Apply(Turn("c", 3, "three")));
    }

    [Fact]
    public void A_speaker_label_always_names_the_source()
    {
        Assert.Equal("You", Turn("a", 1, "x").SpeakerLabel);
        Assert.Equal("Nirman", new ChatTurn("b", 2, ChatTurn.AssistantKind, "x", null, null).SpeakerLabel);
        Assert.Equal("Decision needed", new ChatTurn("c", 3, ChatTurn.ApprovalKind, "x", null, null).SpeakerLabel);
        Assert.Equal("Error", new ChatTurn("d", 4, ChatTurn.ErrorKind, "x", null, null).SpeakerLabel);
        Assert.Equal("System", new ChatTurn("e", 5, ChatTurn.SystemKind, "x", null, null).SpeakerLabel);
    }

    private static ChatTurn Turn(string id, ulong sequence, string text) =>
        new(id, sequence, ChatTurn.UserKind, text, null, null);
}
