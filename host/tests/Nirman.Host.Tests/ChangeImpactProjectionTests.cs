using Nirman.App.Presentation;
using Xunit;

namespace Nirman.Host.Tests;

/// <summary>
/// The change-intelligence presentation contract (TA §87.7). Every dimension
/// is read from the durable structured record the supervisor stored; nothing
/// is inferred from model prose, and a defect in the record is reported rather
/// than displayed as settled.
/// </summary>
public sealed class ChangeImpactProjectionTests
{
    private static string CompleteRecord() => """
    {
      "recordId": "change-record:tx-1",
      "transactionId": "tx-1",
      "projectRevisionAfter": "rev-2",
      "status": "COMPLETE",
      "report": {
        "reportId": "report:tx-1:v1",
        "transactionId": "tx-1",
        "projectionStatus": "COMPLETE",
        "projectRevisionBefore": "rev-1",
        "projectRevisionAfter": "rev-2",
        "requirementIds": ["req-1"],
        "causeType": "REQUIREMENT",
        "causeId": "req-1",
        "changed": ["added HomeScreen"],
        "why": "REQUIREMENT:req-1",
        "files": ["app/src/main/HomeScreen.kt"],
        "runtimeEffects": ["screen:home"],
        "testsAffected": ["HomeTest"],
        "testsRun": ["HomeTest"],
        "previewAffected": ["preview:home"],
        "evidenceInvalidated": ["ev-1"],
        "evidenceRetained": ["ev-2"],
        "verified": ["HomeTest:PASSED"],
        "unresolvedIssues": [],
        "recoveryActions": [],
        "recommendedNextStep": "re-verify the evidence invalidated by this mutation",
        "recommendationSource": "ChangeIntelligenceProjector",
        "recommendationBasis": "evidenceInvalidated:1",
        "requiredAuthority": "EvidenceAuthority",
        "generatedAt": "2026-12-27T00:00:00Z",
        "projectionVersion": 1
      },
      "failureDiagnostics": null,
      "createdAt": "2026-12-27T00:00:00Z",
      "updatedAt": "2026-12-27T00:00:00Z"
    }
    """;

    private static string IncompleteRecord() => """
    {
      "recordId": "change-record:tx-2",
      "transactionId": "tx-2",
      "projectRevisionAfter": "rev-3",
      "status": "INCOMPLETE",
      "report": null,
      "failureDiagnostics": null,
      "createdAt": "2026-12-27T00:00:00Z",
      "updatedAt": "2026-12-27T00:00:00Z"
    }
    """;

    [Fact]
    public void A_complete_record_projects_every_dimension()
    {
        var view = ChangeImpactProjection.ReadRecord(CompleteRecord());

        Assert.Empty(view.Problems);
        Assert.True(view.HasReport);
        Assert.True(view.CanSupportCompletion);
        Assert.Equal("COMPLETE", view.Status);
        Assert.Equal("rev-2", view.ProjectRevisionAfter);
        Assert.Equal(["app/src/main/HomeScreen.kt"], view.Files);
        Assert.Equal(["screen:home"], view.RuntimeEffects);
        Assert.Equal(["HomeTest"], view.TestsAffected);
        Assert.Equal(["HomeTest"], view.TestsRun);
        Assert.Equal(["preview:home"], view.PreviewAffected);
        Assert.Equal(["ev-1"], view.EvidenceInvalidated);
        Assert.Equal(["ev-2"], view.EvidenceRetained);
        Assert.Equal(["HomeTest:PASSED"], view.Verified);
        Assert.Equal("EvidenceAuthority", view.RequiredAuthority);
        Assert.Equal(1L, view.ProjectionVersion);
    }

    [Fact]
    public void Calm_shows_the_summary_and_the_next_action_only()
    {
        var view = ChangeImpactProjection.ReadRecord(CompleteRecord());

        var sections = ChangeImpactView.SectionsFor(ChangeDisclosureMode.Calm);

        Assert.Equal([ChangeSection.Summary, ChangeSection.NextAction], sections);
        Assert.Equal(sections, ChangeImpactProjection.SectionsFor(ChangeDisclosureMode.Calm));
    }

    [Fact]
    public void Inspect_and_developer_show_every_dimension_in_canonical_order()
    {
        var canonical = new[]
        {
            ChangeSection.Summary,
            ChangeSection.Why,
            ChangeSection.Files,
            ChangeSection.RuntimeImpact,
            ChangeSection.Tests,
            ChangeSection.Preview,
            ChangeSection.EvidenceInvalidated,
            ChangeSection.Verified,
            ChangeSection.NextAction,
        };

        Assert.Equal(canonical, ChangeImpactProjection.SectionsFor(ChangeDisclosureMode.Inspect));
        Assert.Equal(canonical, ChangeImpactProjection.SectionsFor(ChangeDisclosureMode.Developer));
        Assert.Equal(9, ChangeImpactProjection.AllSections.Count);
    }

    [Fact]
    public void The_modes_change_presentation_only_and_never_the_view()
    {
        var first = ChangeImpactProjection.ReadRecord(CompleteRecord());
        var second = ChangeImpactProjection.ReadRecord(CompleteRecord());

        Assert.Equal(first.Files, second.Files);
        Assert.Equal(first.Status, second.Status);
        Assert.Equal(first.CanSupportCompletion, second.CanSupportCompletion);
        Assert.Empty(second.Problems);
        Assert.Equal([ChangeSection.Summary, ChangeSection.NextAction], ChangeImpactView.SectionsFor(ChangeDisclosureMode.Calm));
        Assert.Equal(
            ChangeImpactProjection.AllSections,
            ChangeImpactView.SectionsFor(ChangeDisclosureMode.Inspect));
        Assert.Equal(
            ChangeImpactProjection.AllSections,
            ChangeImpactView.SectionsFor(ChangeDisclosureMode.Developer));
    }

    [Fact]
    public void An_incomplete_obligation_is_shown_as_pending_and_cannot_support_completion()
    {
        var view = ChangeImpactProjection.ReadRecord(IncompleteRecord());

        Assert.Empty(view.Problems);
        Assert.False(view.HasReport);
        Assert.False(view.CanSupportCompletion);
        Assert.Equal("INCOMPLETE", view.Status);
        Assert.Equal("Change report pending", view.StatusLabel);
        Assert.Null(view.RecommendedNextStep);
    }

    [Fact]
    public void An_unresolved_record_cannot_support_completion()
    {
        var json = IncompleteRecord()
            .Replace("\"status\": \"INCOMPLETE\"", "\"status\": \"UNRESOLVED\"", StringComparison.Ordinal)
            .Replace(
                "\"failureDiagnostics\": null",
                "\"failureDiagnostics\": \"impact analysis disagrees with the committed revision\"",
                StringComparison.Ordinal);

        var view = ChangeImpactProjection.ReadRecord(json);

        Assert.Empty(view.Problems);
        Assert.False(view.CanSupportCompletion);
        Assert.Equal("Change report unresolved", view.StatusLabel);
        Assert.Contains("disagrees", view.FailureDiagnostics!, StringComparison.Ordinal);
    }

    [Fact]
    public void A_complete_record_without_a_report_is_a_reported_contradiction()
    {
        var json = IncompleteRecord()
            .Replace("\"status\": \"INCOMPLETE\"", "\"status\": \"COMPLETE\"", StringComparison.Ordinal);

        var view = ChangeImpactProjection.ReadRecord(json);

        Assert.False(view.HasReport);
        Assert.False(view.CanSupportCompletion);
        Assert.Contains(view.Problems, problem => problem.Contains("COMPLETE", StringComparison.Ordinal));
    }

    [Fact]
    public void An_incomplete_record_that_already_carries_a_report_is_a_reported_contradiction()
    {
        var json = CompleteRecord()
            .Replace("\"status\": \"COMPLETE\"", "\"status\": \"INCOMPLETE\"", StringComparison.Ordinal);

        var view = ChangeImpactProjection.ReadRecord(json);

        Assert.False(view.CanSupportCompletion);
        Assert.Contains(view.Problems, problem => problem.Contains("INCOMPLETE", StringComparison.Ordinal));
    }

    [Fact]
    public void A_report_bound_to_another_transaction_or_revision_is_rejected()
    {
        var baseRecord = CompleteRecord().ReplaceLineEndings("\n");
        var otherTransaction = baseRecord
            .Replace("\"transactionId\": \"tx-1\",\n    \"projectionStatus\"", "\"transactionId\": \"tx-9\",\n    \"projectionStatus\"", StringComparison.Ordinal);
        var otherRevision = baseRecord
            .Replace("\"projectRevisionAfter\": \"rev-2\",\n    \"requirementIds\"", "\"projectRevisionAfter\": \"rev-9\",\n    \"requirementIds\"", StringComparison.Ordinal);

        var transactionView = ChangeImpactProjection.ReadRecord(otherTransaction);
        var revisionView = ChangeImpactProjection.ReadRecord(otherRevision);

        Assert.False(transactionView.CanSupportCompletion);
        Assert.Contains(transactionView.Problems, problem => problem.Contains("transactionId", StringComparison.Ordinal));
        Assert.False(revisionView.CanSupportCompletion);
        Assert.Contains(revisionView.Problems, problem => problem.Contains("projectRevisionAfter", StringComparison.Ordinal));
    }

    [Fact]
    public void A_no_op_report_whose_revisions_are_equal_is_rejected()
    {
        var json = CompleteRecord()
            .Replace("\"projectRevisionBefore\": \"rev-1\"", "\"projectRevisionBefore\": \"rev-2\"", StringComparison.Ordinal);

        var view = ChangeImpactProjection.ReadRecord(json);

        Assert.False(view.CanSupportCompletion);
        Assert.Contains(view.Problems, problem => problem.Contains("nothing was committed", StringComparison.Ordinal));
    }

    [Fact]
    public void A_report_whose_why_is_not_the_cause_rendering_is_reported_not_trusted()
    {
        var json = CompleteRecord()
            .Replace("\"why\": \"REQUIREMENT:req-1\"", "\"why\": \"I changed HomeScreen.kt as you asked\"", StringComparison.Ordinal);

        var view = ChangeImpactProjection.ReadRecord(json);

        Assert.False(view.CanSupportCompletion);
        Assert.Contains(view.Problems, problem => problem.Contains("why", StringComparison.Ordinal));
    }

    [Fact]
    public void An_unknown_cause_type_is_reported_and_never_mapped_to_a_known_one()
    {
        var json = CompleteRecord()
            .Replace("\"causeType\": \"REQUIREMENT\"", "\"causeType\": \"INTUITION\"", StringComparison.Ordinal);

        var view = ChangeImpactProjection.ReadRecord(json);

        Assert.Equal("INTUITION", view.CauseType);
        Assert.False(view.CanSupportCompletion);
        Assert.Contains(view.Problems, problem => problem.Contains("INTUITION", StringComparison.Ordinal));
    }

    [Fact]
    public void An_unknown_field_is_reported_and_never_inferred_into_a_dimension()
    {
        var json = CompleteRecord()
            .Replace("\"changed\": [\"added HomeScreen\"],", "\"changed\": [\"added HomeScreen\"],\n        \"modelSummary\": \"I edited three files\",", StringComparison.Ordinal);

        var view = ChangeImpactProjection.ReadRecord(json);

        Assert.False(view.CanSupportCompletion);
        Assert.Contains(view.Problems, problem => problem.Contains("modelSummary", StringComparison.Ordinal));
        Assert.Equal(["app/src/main/HomeScreen.kt"], view.Files);
    }

    [Fact]
    public void Missing_lists_are_reported_and_never_filled_from_prose()
    {
        var json = CompleteRecord()
            .Replace("\"files\": [\"app/src/main/HomeScreen.kt\"],", string.Empty, StringComparison.Ordinal);

        var view = ChangeImpactProjection.ReadRecord(json);

        Assert.Empty(view.Files);
        Assert.False(view.CanSupportCompletion);
        Assert.Contains(view.Problems, problem => problem.Contains("files", StringComparison.Ordinal));
    }

    [Fact]
    public void Empty_and_malformed_records_are_reported_not_displayed()
    {
        var empty = ChangeImpactProjection.ReadRecord(string.Empty);
        var garbage = ChangeImpactProjection.ReadRecord("{ not json");
        var notObject = ChangeImpactProjection.ReadRecord("[]");

        Assert.False(empty.CanSupportCompletion);
        Assert.NotEmpty(empty.Problems);
        Assert.False(garbage.CanSupportCompletion);
        Assert.NotEmpty(garbage.Problems);
        Assert.False(notObject.CanSupportCompletion);
        Assert.NotEmpty(notObject.Problems);
    }

    [Fact]
    public void The_status_and_cause_sets_are_the_closed_schema_sets()
    {
        Assert.Equal(3, ChangeReportStatuses.All.Count);
        Assert.Equal(5, ChangeCauseTypes.All.Count);
        Assert.True(ChangeReportStatuses.IsKnown("COMPLETE"));
        Assert.False(ChangeReportStatuses.IsKnown("DONE"));
        Assert.True(ChangeCauseTypes.IsKnown("APPROVED_ACTION"));
        Assert.False(ChangeCauseTypes.IsKnown("MODEL_SAID_SO"));
    }
}
