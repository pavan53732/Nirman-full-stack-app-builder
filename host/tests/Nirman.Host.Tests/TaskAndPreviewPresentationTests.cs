using Nirman.App.Presentation;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// Task-state and preview-truth presentation: the canonical vocabularies are
/// closed, an unknown token is never success, and a stale preview update never
/// overwrites a newer one.
/// </summary>
public sealed class TaskAndPreviewPresentationTests
{
    [Fact]
    public void Every_canonical_task_state_projects_with_a_text_label()
    {
        Assert.Equal(14, TaskStateProjection.CanonicalStates.Count);
        foreach (var state in TaskStateProjection.CanonicalStates)
        {
            var presentation = TaskStateProjection.Project(state);
            Assert.True(TaskStateProjection.IsCanonical(state));
            Assert.Equal(state, presentation.Token);
            Assert.False(string.IsNullOrWhiteSpace(presentation.DisplayName));
            Assert.False(string.IsNullOrWhiteSpace(presentation.Description));
            Assert.Contains(state, presentation.TextLabel, StringComparison.Ordinal);
        }
    }

    [Fact]
    public void The_task_state_set_is_closed_and_has_no_cancelled_state()
    {
        Assert.False(TaskStateProjection.IsCanonical("CANCELLED"));
        Assert.True(TaskStateProjection.IsCanonical("CANCEL_REQUESTED"));
    }

    [Fact]
    public void An_unknown_task_state_is_not_treated_as_completed()
    {
        var presentation = TaskStateProjection.Project("HYPERDRIVE");

        Assert.False(presentation.IsTerminal);
        Assert.False(presentation.IsActive);
        Assert.False(presentation.CanPause);
        Assert.False(presentation.CanResume);
        Assert.False(presentation.CanCancel);
        Assert.True(presentation.NeedsAttention);
        Assert.Equal(PresentationSeverity.Warning, presentation.Severity);
        Assert.Contains("Unrecognized", presentation.DisplayName, StringComparison.Ordinal);
    }

    [Fact]
    public void Cancel_requested_is_terminal_and_offers_no_further_command()
    {
        var presentation = TaskStateProjection.Project("CANCEL_REQUESTED");

        Assert.True(presentation.IsTerminal);
        Assert.False(presentation.CanPause);
        Assert.False(presentation.CanResume);
        Assert.False(presentation.CanCancel);
    }

    [Fact]
    public void Completed_and_escalated_are_terminal()
    {
        Assert.True(TaskStateProjection.Project("COMPLETED").IsTerminal);
        Assert.True(TaskStateProjection.Project("ESCALATED").IsTerminal);
        Assert.False(TaskStateProjection.Project("RUNNING").IsTerminal);
    }

    [Fact]
    public void Every_preview_truth_label_has_a_meaning_and_unknown_is_never_verified()
    {
        Assert.Equal(7, PreviewTruthLabels.All.Count);
        foreach (var label in PreviewTruthLabels.All)
        {
            Assert.DoesNotContain("Unrecognized", PreviewTruthProjection.Describe(label), StringComparison.Ordinal);
        }

        Assert.Contains(
            "never treated as verified",
            PreviewTruthProjection.Describe("SHINY"),
            StringComparison.Ordinal);
    }

    [Fact]
    public void Only_observed_and_verified_are_current_truth()
    {
        var observed = new PreviewTruthState("p1", 1, PreviewTruthLabels.Observed, "seen", 1);
        var verified = new PreviewTruthState("p1", 2, PreviewTruthLabels.Verified, "checked", 2);
        var stale = new PreviewTruthState("p1", 3, PreviewTruthLabels.Stale, "changed", 3);
        var invalidated = new PreviewTruthState("p1", 4, PreviewTruthLabels.Invalidated, "gone", 4);

        Assert.True(observed.CanShowAsCurrent);
        Assert.True(verified.CanShowAsCurrent);
        Assert.False(stale.CanShowAsCurrent);
        Assert.True(stale.IsInvalidated);
        Assert.False(invalidated.CanShowAsCurrent);
        Assert.True(invalidated.IsInvalidated);
    }

    [Fact]
    public void A_newer_preview_revision_replaces_the_truth()
    {
        var current = new PreviewTruthState("p1", 1, PreviewTruthLabels.Requested, "asked", 10);

        var outcome = PreviewTruthProjection.Apply(
            current,
            new PreviewTruthUpdate("p1", 2, PreviewTruthLabels.Observed, "seen", 11),
            out var next);

        Assert.Equal(PreviewTruthApplyOutcome.Applied, outcome);
        Assert.Equal(PreviewTruthLabels.Observed, next!.Label);
        Assert.Equal(2UL, next.Revision);
    }

    [Fact]
    public void An_older_preview_revision_is_ignored()
    {
        var current = new PreviewTruthState("p1", 5, PreviewTruthLabels.Verified, "checked", 50);

        var outcome = PreviewTruthProjection.Apply(
            current,
            new PreviewTruthUpdate("p1", 4, PreviewTruthLabels.Invalidated, "late", 49),
            out var next);

        Assert.Equal(PreviewTruthApplyOutcome.IgnoredStale, outcome);
        Assert.Same(current, next);
    }

    [Fact]
    public void A_conflicting_update_at_the_same_revision_is_quarantined()
    {
        var current = new PreviewTruthState("p1", 5, PreviewTruthLabels.Verified, "checked", 50);

        var outcome = PreviewTruthProjection.Apply(
            current,
            new PreviewTruthUpdate("p1", 5, PreviewTruthLabels.Stale, "different", 51),
            out var next);

        Assert.Equal(PreviewTruthApplyOutcome.Quarantined, outcome);
        Assert.Same(current, next);
    }

    [Fact]
    public void An_identical_update_is_idempotent()
    {
        var current = new PreviewTruthState("p1", 5, PreviewTruthLabels.Verified, "checked", 50);

        var outcome = PreviewTruthProjection.Apply(
            current,
            new PreviewTruthUpdate("p1", 5, PreviewTruthLabels.Verified, "checked", 50),
            out var next);

        Assert.Equal(PreviewTruthApplyOutcome.Duplicate, outcome);
        Assert.Same(current, next);
    }

    [Fact]
    public void An_update_for_another_preview_never_overwrites_this_one()
    {
        var current = new PreviewTruthState("p1", 1, PreviewTruthLabels.Observed, "seen", 1);

        var outcome = PreviewTruthProjection.Apply(
            current,
            new PreviewTruthUpdate("p2", 9, PreviewTruthLabels.Verified, "other", 9),
            out var next);

        Assert.Equal(PreviewTruthApplyOutcome.Quarantined, outcome);
        Assert.Same(current, next);
    }
}
