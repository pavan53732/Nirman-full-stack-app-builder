//! `ChangeIntelligenceProjector`: the read-only change-impact projector
//! (BS §83, TA §87.2–§87.4, §87.6; milestone M122).
//!
//! The projector derives one `ChangeImpactReport` from the committed
//! `ConstructionTransaction`, impact analysis, validation results,
//! `PreviewRevision`, and `EvidenceAuthority` state, in the fixed precedence of
//! TA §87.2. It mutates no project state, grants no permission, approves no
//! evidence, and marks no completion; every field comes from the authoritative
//! source TA §87.1 names for it, and no field is ever fabricated (TA §87.4).
//!
//! When an authoritative source is missing or bound to another revision the
//! projector returns a typed gap instead of a report: the record stays
//! `INCOMPLETE` when recovery can still supply the missing result, and becomes
//! `UNRESOLVED` when the authoritative sources disagree (TA §87.6 step 4).

use crate::change::{ChangeCauseType, ChangeImpactReport, ProjectionStatus};

/// The typed reason a projection cannot produce a complete report
/// (TA §87.6 step 4).
///
/// TA §87.6 names six conditions. A projector call that supplies no `reportId`
/// or no `generatedAt` is the same kind of missing input and is reported as
/// its own typed gap rather than fabricated into a placeholder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProjectionGap {
    /// The committed transaction state is missing or names no mutation.
    MissingTransactionState,
    /// The projector was given no `reportId` or no `generatedAt`.
    MissingProjectionMetadata,
    /// The mutation's revision identity is stale or self-contradictory: the
    /// base equals the committed revision (ADR-251 no-op boundary) or an
    /// impact/validation source was computed at another revision.
    InconsistentRevisionIdentity,
    /// Impact analysis for the committed revision is missing.
    IncompleteImpactData,
    /// Validation results for the committed revision are missing.
    UnavailableValidationResults,
    /// The preview state does not belong to the committed revision.
    PreviewIdentityMismatch,
    /// The evidence state does not belong to the committed revision.
    EvidenceStateDisagreement,
}

impl ProjectionGap {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingTransactionState => "MISSING_TRANSACTION_STATE",
            Self::MissingProjectionMetadata => "MISSING_PROJECTION_METADATA",
            Self::InconsistentRevisionIdentity => "INCONSISTENT_REVISION_IDENTITY",
            Self::IncompleteImpactData => "INCOMPLETE_IMPACT_DATA",
            Self::UnavailableValidationResults => "UNAVAILABLE_VALIDATION_RESULTS",
            Self::PreviewIdentityMismatch => "PREVIEW_IDENTITY_MISMATCH",
            Self::EvidenceStateDisagreement => "EVIDENCE_STATE_DISAGREEMENT",
        }
    }

    /// Whether recovery can still reconcile the gap by later supplying the
    /// missing authoritative result (`true`), or the authoritative sources
    /// disagree and the record becomes `UNRESOLVED` (`false`) — TA §87.6
    /// step 4.
    pub const fn is_reconcilable(self) -> bool {
        matches!(
            self,
            Self::MissingTransactionState
                | Self::MissingProjectionMetadata
                | Self::IncompleteImpactData
                | Self::UnavailableValidationResults
        )
    }
}

/// The typed record of why one projection pass produced no complete report.
///
/// The diagnostics string is derived from the gap tokens alone: the projector
/// writes no free prose about state it did not observe (TA §87.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionFailure {
    /// The typed gaps, in declaration order and without duplicates.
    pub gaps: Vec<ProjectionGap>,
}

impl ProjectionFailure {
    /// Build a failure from `gaps`.
    pub fn new(mut gaps: Vec<ProjectionGap>) -> Self {
        gaps.sort_unstable();
        gaps.dedup();
        Self { gaps }
    }

    /// The durable `failureDiagnostics` token string.
    pub fn diagnostics(&self) -> String {
        let tokens: Vec<&str> = self.gaps.iter().map(|gap| gap.as_str()).collect();
        format!("PROJECTION_GAP:{}", tokens.join("+"))
    }
}

/// The outcome of one read-only projection pass (TA §87.6 step 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectionOutcome {
    /// Every authoritative source is present and agrees:
    /// `INCOMPLETE → COMPLETE`.
    Complete(Box<ChangeImpactReport>),
    /// Authoritative inputs are missing: the record stays `INCOMPLETE` and
    /// `RecoveryAuthority` may schedule reconstruction.
    Incomplete(ProjectionFailure),
    /// Authoritative sources disagree: the record becomes `UNRESOLVED` and
    /// cannot support completion.
    Unresolved(ProjectionFailure),
}

impl ProjectionOutcome {
    /// The projected report, when the outcome is `Complete`.
    pub fn report(&self) -> Option<&ChangeImpactReport> {
        match self {
            Self::Complete(report) => Some(report),
            _ => None,
        }
    }
}

/// The committed `ConstructionTransaction` as the projector reads it.
///
/// TA §87.1 makes the transaction authoritative for `transactionId`, both
/// revisions, `requirementIds`, `causeType`/`causeId`, `changed`, and `files`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectionTransaction {
    /// `transactionId`.
    pub transaction_id: String,
    /// `projectRevisionBefore`.
    pub project_revision_before: String,
    /// `projectRevisionAfter`, the committed revision.
    pub project_revision_after: String,
    /// Causal requirement, goal, or directive ids.
    pub requirement_ids: Vec<String>,
    /// `causeType`.
    pub cause_type: ChangeCauseType,
    /// `causeId`.
    pub cause_id: String,
    /// The mutation record summary.
    pub changed: Vec<String>,
    /// The actual changed paths.
    pub files: Vec<String>,
}

/// `ImpactAnalysis` as the projector reads it: the affected surface graph at
/// the committed revision.
///
/// TA §87.1 makes it authoritative for `runtimeEffects`; TA §87.3 requires it
/// to name the asset, toolchain, and integration surfaces the mutation
/// invalidates.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectionImpact {
    /// The revision this analysis was computed at.
    pub project_revision: String,
    /// `runtimeEffects`.
    pub runtime_effects: Vec<String>,
    /// Asset surfaces invalidated by the mutation.
    pub invalidated_assets: Vec<String>,
    /// Toolchain surfaces invalidated by the mutation.
    pub invalidated_toolchain: Vec<String>,
    /// Integration surfaces invalidated by the mutation.
    pub invalidated_integrations: Vec<String>,
}

/// `ValidationResult` as the projector reads it.
///
/// TA §87.1 makes it authoritative for `testsAffected`, `testsRun`,
/// `verified`, and `unresolvedIssues`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectionValidation {
    /// The revision this validation was computed at.
    pub project_revision: String,
    /// `testsAffected`.
    pub tests_affected: Vec<String>,
    /// `testsRun`.
    pub tests_run: Vec<String>,
    /// `verified`, from authoritative verification results only.
    pub verified: Vec<String>,
    /// `unresolvedIssues`.
    pub unresolved_issues: Vec<String>,
}

/// `PreviewRevision` as the projector reads it (authoritative for
/// `previewAffected`, TA §87.1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectionPreview {
    /// The revision this preview state belongs to.
    pub project_revision: String,
    /// `previewAffected`.
    pub preview_affected: Vec<String>,
}

/// `EvidenceAuthority` state as the projector reads it (authoritative for
/// `evidenceInvalidated` and `evidenceRetained`, TA §87.1).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectionEvidence {
    /// The revision this evidence state belongs to.
    pub project_revision: String,
    /// `evidenceInvalidated`.
    pub evidence_invalidated: Vec<String>,
    /// `evidenceRetained`.
    pub evidence_retained: Vec<String>,
}

/// `RecoveryAuthority` state as the projector reads it: the sole source of
/// `recoveryActions` (TA §87.4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectionRecovery {
    /// `recoveryActions`.
    pub recovery_actions: Vec<String>,
}

/// Every authoritative source one projection pass reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangeProjectionInputs {
    /// The committed `ConstructionTransaction` (required).
    pub transaction: ProjectionTransaction,
    /// Impact analysis for the committed revision (required for `COMPLETE`).
    pub impact: Option<ProjectionImpact>,
    /// Validation results for the committed revision (required for `COMPLETE`).
    pub validation: Option<ProjectionValidation>,
    /// Preview state for the committed revision (required for `COMPLETE`).
    pub preview: Option<ProjectionPreview>,
    /// Evidence state for the committed revision (required for `COMPLETE`).
    pub evidence: Option<ProjectionEvidence>,
    /// Recovery state, when `RecoveryAuthority` holds any (optional: no
    /// recovery actions is a legitimate empty set).
    pub recovery: Option<ProjectionRecovery>,
    /// `reportId`, assigned by the projector's caller.
    pub report_id: String,
    /// `generatedAt`, from the projector's clock.
    pub generated_at: String,
    /// `projectionVersion`; `0` selects the projector's schema version.
    pub projection_version: u64,
}

/// The invalidation categories TA §87.3 requires the projector to expose:
/// source, asset, toolchain, preview, test, integration, and evidence.
///
/// Every list is an authoritative list copied from its owning source — the
/// changed paths of the committed transaction, impact analysis, the preview
/// state, validation results, and the evidence state. The projector classifies
/// nothing by path heuristics and invents no entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangeInvalidationProjection {
    /// Source paths the mutation invalidates (`files` of the transaction).
    pub source: Vec<String>,
    /// Asset surfaces invalidated (impact analysis).
    pub asset: Vec<String>,
    /// Toolchain surfaces invalidated (impact analysis).
    pub toolchain: Vec<String>,
    /// Preview surfaces invalidated (preview state).
    pub preview: Vec<String>,
    /// Tests invalidated (validation results).
    pub test: Vec<String>,
    /// Integration surfaces invalidated (impact analysis).
    pub integration: Vec<String>,
    /// Evidence invalidated (evidence state).
    pub evidence: Vec<String>,
}

impl ChangeInvalidationProjection {
    /// Every category TA §87.3 names.
    pub const CATEGORIES: [&'static str; 7] = [
        "source",
        "asset",
        "toolchain",
        "preview",
        "test",
        "integration",
        "evidence",
    ];

    /// The entry list of one named category.
    pub fn category(&self, name: &str) -> Option<&[String]> {
        match name {
            "source" => Some(&self.source),
            "asset" => Some(&self.asset),
            "toolchain" => Some(&self.toolchain),
            "preview" => Some(&self.preview),
            "test" => Some(&self.test),
            "integration" => Some(&self.integration),
            "evidence" => Some(&self.evidence),
            _ => None,
        }
    }

    /// Whether every category is empty.
    pub fn is_empty(&self) -> bool {
        Self::CATEGORIES
            .iter()
            .all(|name| self.category(name).is_some_and(<[String]>::is_empty))
    }
}

/// The advisory recommendation the projector attaches to a complete report.
struct Recommendation {
    next_step: Option<String>,
    source: Option<String>,
    basis: Option<String>,
    required_authority: Option<String>,
}

/// The read-only change-impact projector (TA §87.2, §87.4).
///
/// It derives a `ChangeImpactReport` from the committed transaction, impact
/// analysis, validation results, `PreviewRevision`, and `EvidenceAuthority`
/// state, in the fixed precedence of TA §87.2. It mutates no project state,
/// grants no permission, approves no evidence, and marks no completion; every
/// field comes from the authoritative source TA §87.1 names for it.
#[derive(Debug, Clone, Copy, Default)]
pub struct ChangeIntelligenceProjector;

impl ChangeIntelligenceProjector {
    /// The projection schema version this projector writes.
    pub const SCHEMA_VERSION: u64 = 1;
    /// The analysis component name recorded in `recommendationSource`.
    pub const NAME: &'static str = "ChangeIntelligenceProjector";

    /// A projector value.
    pub const fn new() -> Self {
        Self
    }

    /// The invalidation categories this mutation produces (TA §87.3).
    pub fn invalidation(&self, inputs: &ChangeProjectionInputs) -> ChangeInvalidationProjection {
        ChangeInvalidationProjection {
            source: inputs.transaction.files.clone(),
            asset: inputs
                .impact
                .as_ref()
                .map(|impact| impact.invalidated_assets.clone())
                .unwrap_or_default(),
            toolchain: inputs
                .impact
                .as_ref()
                .map(|impact| impact.invalidated_toolchain.clone())
                .unwrap_or_default(),
            preview: inputs
                .preview
                .as_ref()
                .map(|preview| preview.preview_affected.clone())
                .unwrap_or_default(),
            test: inputs
                .validation
                .as_ref()
                .map(|validation| validation.tests_affected.clone())
                .unwrap_or_default(),
            integration: inputs
                .impact
                .as_ref()
                .map(|impact| impact.invalidated_integrations.clone())
                .unwrap_or_default(),
            evidence: inputs
                .evidence
                .as_ref()
                .map(|evidence| evidence.evidence_invalidated.clone())
                .unwrap_or_default(),
        }
    }

    /// Project one `ChangeImpactReport` from authoritative sources only.
    ///
    /// The result is `Complete` only when every required source is present and
    /// bound to the committed revision. A missing source is a typed
    /// `Incomplete` gap; a source bound to another revision, or a mutation
    /// whose base revision equals its committed revision, is a typed
    /// `Unresolved` gap. No field is ever fabricated (TA §87.4, §87.6).
    pub fn project(&self, inputs: &ChangeProjectionInputs) -> ProjectionOutcome {
        let transaction = &inputs.transaction;
        let revision = transaction.project_revision_after.trim();
        let before = transaction.project_revision_before.trim();
        let mut gaps: Vec<ProjectionGap> = Vec::new();
        let revision_missing = revision.is_empty();

        if transaction.transaction_id.trim().is_empty()
            || revision.is_empty()
            || before.is_empty()
            || transaction.cause_id.trim().is_empty()
            || (transaction.changed.is_empty() && transaction.files.is_empty())
        {
            gaps.push(ProjectionGap::MissingTransactionState);
        }
        if !revision_missing && !before.is_empty() && before == revision {
            // ADR-251: a mutation whose committed state equals its base commits
            // nothing and mints no revision, so it can never be a report.
            gaps.push(ProjectionGap::InconsistentRevisionIdentity);
        }
        if inputs.report_id.trim().is_empty() || inputs.generated_at.trim().is_empty() {
            gaps.push(ProjectionGap::MissingProjectionMetadata);
        }
        match &inputs.impact {
            None => gaps.push(ProjectionGap::IncompleteImpactData),
            Some(impact) if !revision_missing && impact.project_revision.trim() != revision => {
                gaps.push(ProjectionGap::InconsistentRevisionIdentity);
            }
            Some(_) => {}
        }
        match &inputs.validation {
            None => gaps.push(ProjectionGap::UnavailableValidationResults),
            Some(validation)
                if !revision_missing && validation.project_revision.trim() != revision =>
            {
                gaps.push(ProjectionGap::InconsistentRevisionIdentity);
            }
            Some(_) => {}
        }
        match &inputs.preview {
            None => gaps.push(ProjectionGap::PreviewIdentityMismatch),
            Some(preview) if !revision_missing && preview.project_revision.trim() != revision => {
                gaps.push(ProjectionGap::PreviewIdentityMismatch);
            }
            Some(_) => {}
        }
        match &inputs.evidence {
            None => gaps.push(ProjectionGap::EvidenceStateDisagreement),
            Some(evidence) if !revision_missing && evidence.project_revision.trim() != revision => {
                gaps.push(ProjectionGap::EvidenceStateDisagreement);
            }
            Some(_) => {}
        }

        if !gaps.is_empty() {
            let failure = ProjectionFailure::new(gaps);
            if failure.gaps.iter().any(|gap| !gap.is_reconcilable()) {
                return ProjectionOutcome::Unresolved(failure);
            }
            return ProjectionOutcome::Incomplete(failure);
        }

        let (Some(impact), Some(validation), Some(preview), Some(evidence)) = (
            inputs.impact.as_ref(),
            inputs.validation.as_ref(),
            inputs.preview.as_ref(),
            inputs.evidence.as_ref(),
        ) else {
            // Unreachable: an absent source already pushed its gap above.
            return ProjectionOutcome::Incomplete(ProjectionFailure::new(vec![
                ProjectionGap::IncompleteImpactData,
            ]));
        };

        let recovery_actions: Vec<String> = inputs
            .recovery
            .as_ref()
            .map(|recovery| recovery.recovery_actions.clone())
            .unwrap_or_default();
        let recommendation = Self::recommend(validation, evidence, &recovery_actions);
        let projection_version = if inputs.projection_version == 0 {
            Self::SCHEMA_VERSION
        } else {
            inputs.projection_version
        };
        let report = ChangeImpactReport {
            report_id: inputs.report_id.clone(),
            transaction_id: transaction.transaction_id.clone(),
            projection_status: ProjectionStatus::Complete,
            project_revision_before: before.to_owned(),
            project_revision_after: revision.to_owned(),
            requirement_ids: transaction.requirement_ids.clone(),
            cause_type: transaction.cause_type,
            cause_id: transaction.cause_id.clone(),
            changed: transaction.changed.clone(),
            why: ChangeImpactReport::why_for(transaction.cause_type, &transaction.cause_id),
            files: transaction.files.clone(),
            runtime_effects: impact.runtime_effects.clone(),
            tests_affected: validation.tests_affected.clone(),
            tests_run: validation.tests_run.clone(),
            preview_affected: preview.preview_affected.clone(),
            evidence_invalidated: evidence.evidence_invalidated.clone(),
            evidence_retained: evidence.evidence_retained.clone(),
            verified: validation.verified.clone(),
            unresolved_issues: validation.unresolved_issues.clone(),
            recovery_actions,
            recommended_next_step: recommendation.next_step,
            recommendation_source: recommendation.source,
            recommendation_basis: recommendation.basis,
            required_authority: recommendation.required_authority,
            generated_at: inputs.generated_at.clone(),
            projection_version,
        };
        debug_assert!(report.is_valid());
        ProjectionOutcome::Complete(Box::new(report))
    }

    /// The strictly advisory next-step recommendation (TA §87.1, §87.4).
    ///
    /// It is derived deterministically from validation, evidence, and recovery
    /// state in a fixed order, records the analysis component and the
    /// authoritative list it rests on, and names the authority that must act
    /// on it. It grants nothing and is never a completion claim.
    fn recommend(
        validation: &ProjectionValidation,
        evidence: &ProjectionEvidence,
        recovery_actions: &[String],
    ) -> Recommendation {
        let unresolved = !validation.unresolved_issues.is_empty();
        let invalidated = !evidence.evidence_invalidated.is_empty();
        let unrun: Vec<&String> = validation
            .tests_affected
            .iter()
            .filter(|test| !validation.tests_run.contains(test))
            .collect();
        let (next_step, basis, required_authority) = if unresolved {
            (
                Some("resolve the unresolved issues before claiming completion".to_owned()),
                format!("unresolvedIssues:{}", validation.unresolved_issues.len()),
                Some("ValidationAuthority".to_owned()),
            )
        } else if invalidated {
            (
                Some("re-verify the evidence invalidated by this mutation".to_owned()),
                format!(
                    "evidenceInvalidated:{}",
                    evidence.evidence_invalidated.len()
                ),
                Some("EvidenceAuthority".to_owned()),
            )
        } else if !unrun.is_empty() {
            (
                Some("run the affected tests that have not been run".to_owned()),
                format!(
                    "testsAffected:{}:testsRun:{}",
                    validation.tests_affected.len(),
                    validation.tests_run.len()
                ),
                Some("ValidationAuthority".to_owned()),
            )
        } else if !recovery_actions.is_empty() {
            (
                Some("continue the recovery actions the recovery authority scheduled".to_owned()),
                format!("recoveryActions:{}", recovery_actions.len()),
                Some("RecoveryAuthority".to_owned()),
            )
        } else {
            (None, String::new(), None)
        };
        match next_step {
            Some(next_step) => Recommendation {
                next_step: Some(next_step),
                source: Some(Self::NAME.to_owned()),
                basis: Some(basis),
                required_authority,
            },
            None => Recommendation {
                next_step: None,
                source: None,
                basis: None,
                required_authority: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::{
        CHANGE_IMPACT_REPORT_FIELDS, ChangeReportRecord, ChangeReportStatus, FieldProvenance,
    };

    fn transaction() -> ProjectionTransaction {
        ProjectionTransaction {
            transaction_id: "tx-1".into(),
            project_revision_before: "rev-0".into(),
            project_revision_after: "rev-1".into(),
            requirement_ids: vec!["req-1".into()],
            cause_type: ChangeCauseType::Requirement,
            cause_id: "req-1".into(),
            changed: vec!["added HomeScreen".into()],
            files: vec!["app/src/main/HomeScreen.kt".into()],
        }
    }

    fn inputs() -> ChangeProjectionInputs {
        ChangeProjectionInputs {
            transaction: transaction(),
            impact: Some(ProjectionImpact {
                project_revision: "rev-1".into(),
                runtime_effects: vec!["screen:home".into()],
                invalidated_assets: vec!["asset:icon".into()],
                invalidated_toolchain: vec!["toolchain:gradle".into()],
                invalidated_integrations: vec!["integration:api".into()],
            }),
            validation: Some(ProjectionValidation {
                project_revision: "rev-1".into(),
                tests_affected: vec!["HomeTest".into()],
                tests_run: vec!["HomeTest".into()],
                verified: vec!["HomeTest:PASSED".into()],
                unresolved_issues: Vec::new(),
            }),
            preview: Some(ProjectionPreview {
                project_revision: "rev-1".into(),
                preview_affected: vec!["preview:home".into()],
            }),
            evidence: Some(ProjectionEvidence {
                project_revision: "rev-1".into(),
                evidence_invalidated: vec!["ev-1".into()],
                evidence_retained: vec!["ev-keep".into()],
            }),
            recovery: None,
            report_id: "report-tx-1-v1".into(),
            generated_at: "2026-12-27T00:00:00Z".into(),
            projection_version: 1,
        }
    }

    #[test]
    fn a_complete_projection_binds_every_field_to_its_authoritative_source() {
        let projector = ChangeIntelligenceProjector::new();
        let outcome = projector.project(&inputs());
        let report = outcome.report().expect("complete projection");

        assert!(report.is_valid());
        assert_eq!(report.transaction_id, "tx-1");
        assert_eq!(report.project_revision_before, "rev-0");
        assert_eq!(report.project_revision_after, "rev-1");
        assert_eq!(report.requirement_ids, vec!["req-1"]);
        assert_eq!(report.cause_type, ChangeCauseType::Requirement);
        assert_eq!(report.cause_id, "req-1");
        assert_eq!(report.why, "REQUIREMENT:req-1");
        assert_eq!(report.files, vec!["app/src/main/HomeScreen.kt"]);
        assert_eq!(report.runtime_effects, vec!["screen:home"]);
        assert_eq!(report.tests_affected, vec!["HomeTest"]);
        assert_eq!(report.tests_run, vec!["HomeTest"]);
        assert_eq!(report.preview_affected, vec!["preview:home"]);
        assert_eq!(report.evidence_invalidated, vec!["ev-1"]);
        assert_eq!(report.evidence_retained, vec!["ev-keep"]);
        assert_eq!(report.verified, vec!["HomeTest:PASSED"]);
        assert!(report.unresolved_issues.is_empty());
        assert!(report.recovery_actions.is_empty());
        assert_eq!(report.generated_at, "2026-12-27T00:00:00Z");
        assert_eq!(report.projection_version, 1);
        assert_eq!(CHANGE_IMPACT_REPORT_FIELDS.len(), 26);
    }

    #[test]
    fn recovery_actions_come_only_from_the_recovery_authority() {
        let projector = ChangeIntelligenceProjector::new();
        let without = inputs();
        let report = projector.project(&without);
        assert!(report.report().expect("report").recovery_actions.is_empty());

        let mut with = inputs();
        with.recovery = Some(ProjectionRecovery {
            recovery_actions: vec!["retry-build".into()],
        });
        let outcome = projector.project(&with);
        assert_eq!(
            outcome.report().expect("report").recovery_actions,
            vec!["retry-build"]
        );
    }

    #[test]
    fn a_missing_source_is_a_typed_incomplete_gap_never_a_fabricated_field() {
        let projector = ChangeIntelligenceProjector::new();
        let mut missing_impact = inputs();
        missing_impact.impact = None;
        match projector.project(&missing_impact) {
            ProjectionOutcome::Incomplete(failure) => {
                assert_eq!(failure.gaps, vec![ProjectionGap::IncompleteImpactData]);
                assert_eq!(
                    failure.diagnostics(),
                    "PROJECTION_GAP:INCOMPLETE_IMPACT_DATA"
                );
            }
            other => panic!("expected typed incomplete, got {other:?}"),
        }

        let mut missing_validation = inputs();
        missing_validation.validation = None;
        match projector.project(&missing_validation) {
            ProjectionOutcome::Incomplete(failure) => {
                assert_eq!(
                    failure.gaps,
                    vec![ProjectionGap::UnavailableValidationResults]
                );
            }
            other => panic!("expected typed incomplete, got {other:?}"),
        }

        let mut missing_metadata = inputs();
        missing_metadata.generated_at = String::new();
        match projector.project(&missing_metadata) {
            ProjectionOutcome::Incomplete(failure) => {
                assert_eq!(failure.gaps, vec![ProjectionGap::MissingProjectionMetadata]);
            }
            other => panic!("expected typed incomplete, got {other:?}"),
        }
    }

    #[test]
    fn a_stale_source_revision_is_unresolved_not_reported() {
        let projector = ChangeIntelligenceProjector::new();
        let mut stale_impact = inputs();
        stale_impact
            .impact
            .as_mut()
            .expect("impact")
            .project_revision = "rev-0".into();
        match projector.project(&stale_impact) {
            ProjectionOutcome::Unresolved(failure) => {
                assert_eq!(
                    failure.gaps,
                    vec![ProjectionGap::InconsistentRevisionIdentity]
                );
            }
            other => panic!("expected unresolved, got {other:?}"),
        }

        let mut stale_preview = inputs();
        stale_preview
            .preview
            .as_mut()
            .expect("preview")
            .project_revision = "rev-stale".into();
        match projector.project(&stale_preview) {
            ProjectionOutcome::Unresolved(failure) => {
                assert_eq!(failure.gaps, vec![ProjectionGap::PreviewIdentityMismatch]);
            }
            other => panic!("expected unresolved, got {other:?}"),
        }

        let mut stale_evidence = inputs();
        stale_evidence
            .evidence
            .as_mut()
            .expect("evidence")
            .project_revision = "rev-stale".into();
        match projector.project(&stale_evidence) {
            ProjectionOutcome::Unresolved(failure) => {
                assert_eq!(failure.gaps, vec![ProjectionGap::EvidenceStateDisagreement]);
            }
            other => panic!("expected unresolved, got {other:?}"),
        }
    }

    #[test]
    fn a_no_op_boundary_mutation_is_never_projected() {
        let projector = ChangeIntelligenceProjector::new();
        let mut noop = inputs();
        noop.transaction.project_revision_before = "rev-1".into();
        match projector.project(&noop) {
            ProjectionOutcome::Unresolved(failure) => {
                assert_eq!(
                    failure.gaps,
                    vec![ProjectionGap::InconsistentRevisionIdentity]
                );
            }
            other => panic!("expected unresolved no-op rejection, got {other:?}"),
        }
    }

    #[test]
    fn a_missing_transaction_state_is_a_typed_gap() {
        let projector = ChangeIntelligenceProjector::new();
        let mut empty = inputs();
        empty.transaction = ProjectionTransaction::default();
        match projector.project(&empty) {
            ProjectionOutcome::Incomplete(failure) => {
                assert!(
                    failure
                        .gaps
                        .contains(&ProjectionGap::MissingTransactionState)
                );
            }
            other => panic!("expected typed incomplete, got {other:?}"),
        }
    }

    #[test]
    fn the_invalidation_projection_exposes_all_seven_categories() {
        let projector = ChangeIntelligenceProjector::new();
        let invalidation = projector.invalidation(&inputs());
        assert_eq!(ChangeInvalidationProjection::CATEGORIES.len(), 7);
        assert!(!invalidation.is_empty());
        assert_eq!(invalidation.source, vec!["app/src/main/HomeScreen.kt"]);
        assert_eq!(invalidation.asset, vec!["asset:icon"]);
        assert_eq!(invalidation.toolchain, vec!["toolchain:gradle"]);
        assert_eq!(invalidation.preview, vec!["preview:home"]);
        assert_eq!(invalidation.test, vec!["HomeTest"]);
        assert_eq!(invalidation.integration, vec!["integration:api"]);
        assert_eq!(invalidation.evidence, vec!["ev-1"]);
        for category in ChangeInvalidationProjection::CATEGORIES {
            assert!(invalidation.category(category).is_some(), "{category}");
        }
        assert!(invalidation.category("runtime").is_none());
    }

    #[test]
    fn the_recommended_next_step_is_advisory_and_names_its_authority() {
        let projector = ChangeIntelligenceProjector::new();
        let report = projector.project(&inputs());
        let report = report.report().expect("report");
        // ev-1 is invalidated, so the recommendation asks EvidenceAuthority to
        // re-verify it; it is derived from authoritative lists only.
        assert!(report.recommended_next_step.is_some());
        assert_eq!(
            report.recommendation_source.as_deref(),
            Some("ChangeIntelligenceProjector")
        );
        assert_eq!(
            report.recommendation_basis.as_deref(),
            Some("evidenceInvalidated:1")
        );
        assert_eq!(
            report.required_authority.as_deref(),
            Some("EvidenceAuthority")
        );

        // A report with nothing outstanding carries no fabricated recommendation.
        let mut settled = inputs();
        settled
            .evidence
            .as_mut()
            .expect("evidence")
            .evidence_invalidated = Vec::new();
        let report = projector.project(&settled);
        let report = report.report().expect("report");
        assert!(report.recommended_next_step.is_none());
        assert!(report.recommendation_source.is_none());
        assert!(report.recommendation_basis.is_none());
        assert!(report.required_authority.is_none());
    }

    #[test]
    fn unresolved_issues_take_precedence_over_invalidated_evidence() {
        let projector = ChangeIntelligenceProjector::new();
        let mut inputs = inputs();
        inputs
            .validation
            .as_mut()
            .expect("validation")
            .unresolved_issues = vec!["PreviewStillStale".into()];
        let report = projector.project(&inputs);
        let report = report.report().expect("report");
        assert_eq!(
            report.recommendation_basis.as_deref(),
            Some("unresolvedIssues:1")
        );
        assert_eq!(
            report.required_authority.as_deref(),
            Some("ValidationAuthority")
        );
        assert_eq!(report.unresolved_issues, vec!["PreviewStillStale"]);
    }

    #[test]
    fn the_complete_report_can_complete_its_record_and_then_never_mutates() {
        let projector = ChangeIntelligenceProjector::new();
        let report = projector
            .project(&inputs())
            .report()
            .cloned()
            .expect("report");
        let mut record = ChangeReportRecord::new("record-tx-1", "tx-1", "rev-1", "t0");
        assert!(!record.supports_completion());
        record
            .complete(report.clone(), "t1")
            .expect("INCOMPLETE -> COMPLETE");
        assert_eq!(record.status, ChangeReportStatus::Complete);
        assert!(record.supports_completion());
        assert!(!record.is_mutable());
        // COMPLETE cannot become INCOMPLETE or be modified.
        assert!(record.complete(report, "t2").is_err());
        assert!(record.mark_unresolved("late failure", "t2").is_err());
        assert_eq!(record.updated_at, "t1");
    }

    #[test]
    fn the_projected_report_keeps_the_field_provenance_table_closed() {
        let projector = ChangeIntelligenceProjector::new();
        let report = projector.project(&inputs());
        let report = report.report().expect("report");
        assert_eq!(ChangeImpactReport::field_provenance().len(), 26);
        assert_eq!(report.projection_status.as_str(), "COMPLETE");
        assert_eq!(
            ChangeImpactReport::field_provenance()[0],
            ("reportId", FieldProvenance::Projector)
        );
        assert_eq!(
            ChangeReportRecord::new("r", "t", "rev", "t0").status,
            ChangeReportStatus::Incomplete
        );
    }
}
