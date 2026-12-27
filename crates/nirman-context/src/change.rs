//! Change-intelligence inputs to context assembly (BS §83, TA §87; M122).
//!
//! The atomic mutation reporting unit is the committed
//! `ConstructionTransaction`: `MutationReportUnit = committed
//! ConstructionTransaction`. Exactly one `ChangeReportRecord` exists per
//! committed transaction, and it may transition only
//! `INCOMPLETE → COMPLETE` or `INCOMPLETE → UNRESOLVED`. A `COMPLETE` report is
//! immutable.
//!
//! This module implements the canonical record types, their lifecycle, the
//! deterministic source precedence, and the advisory context inputs a
//! `ChangeImpactReport` contributes to retrieval. It is a read-only
//! projection: it never mutates project state, grants permission, approves
//! evidence, or marks completion.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// The status of a `ChangeReportRecord` (BS §83.1).
///
/// It is the authoritative lifecycle state of the reporting unit;
/// `ChangeImpactReport.projectionStatus` is immutable and informational.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChangeReportStatus {
    /// The report has not been projected yet.
    #[default]
    Incomplete,
    /// The report is complete and immutable.
    Complete,
    /// Authoritative inputs could not be reconciled.
    Unresolved,
}

impl ChangeReportStatus {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Incomplete => "INCOMPLETE",
            Self::Complete => "COMPLETE",
            Self::Unresolved => "UNRESOLVED",
        }
    }

    /// Whether a transition to `next` is permitted.
    ///
    /// Only `INCOMPLETE → COMPLETE` and `INCOMPLETE → UNRESOLVED` are legal.
    /// `COMPLETE → INCOMPLETE` and any mutation of a complete report are
    /// rejected.
    pub const fn can_transition_to(self, next: Self) -> bool {
        matches!(self, Self::Incomplete) && matches!(next, Self::Complete | Self::Unresolved)
    }
}

/// The immutable projection status of a `ChangeImpactReport`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProjectionStatus {
    /// The projection is complete.
    #[default]
    Complete,
}

impl ProjectionStatus {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "COMPLETE",
        }
    }
}

/// The single authoritative causal source of a mutation (BS §83.1).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChangeCauseType {
    /// A construction requirement.
    #[default]
    Requirement,
    /// A goal.
    Goal,
    /// A user directive.
    Directive,
    /// A repair cause.
    RepairCause,
    /// An approved action.
    ApprovedAction,
}

impl ChangeCauseType {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Requirement => "REQUIREMENT",
            Self::Goal => "GOAL",
            Self::Directive => "DIRECTIVE",
            Self::RepairCause => "REPAIR_CAUSE",
            Self::ApprovedAction => "APPROVED_ACTION",
        }
    }
}

/// The deterministic source precedence of TA §87.2.
///
/// The variants are declared in precedence order, highest first.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SourcePrecedence {
    /// The committed `ConstructionTransaction`.
    #[default]
    ConstructionTransaction,
    /// Impact analysis.
    ImpactAnalysis,
    /// The validation result.
    ValidationResult,
    /// The preview revision.
    PreviewRevision,
    /// The evidence authority.
    EvidenceAuthority,
    /// The recovery authority.
    RecoveryAuthority,
}

impl SourcePrecedence {
    /// Every source, highest precedence first.
    pub const ORDERED: [SourcePrecedence; 6] = [
        SourcePrecedence::ConstructionTransaction,
        SourcePrecedence::ImpactAnalysis,
        SourcePrecedence::ValidationResult,
        SourcePrecedence::PreviewRevision,
        SourcePrecedence::EvidenceAuthority,
        SourcePrecedence::RecoveryAuthority,
    ];

    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ConstructionTransaction => "CONSTRUCTION_TRANSACTION",
            Self::ImpactAnalysis => "IMPACT_ANALYSIS",
            Self::ValidationResult => "VALIDATION_RESULT",
            Self::PreviewRevision => "PREVIEW_REVISION",
            Self::EvidenceAuthority => "EVIDENCE_AUTHORITY",
            Self::RecoveryAuthority => "RECOVERY_AUTHORITY",
        }
    }

    /// The precedence rank; lower is more authoritative.
    pub const fn rank(self) -> u8 {
        match self {
            Self::ConstructionTransaction => 0,
            Self::ImpactAnalysis => 1,
            Self::ValidationResult => 2,
            Self::PreviewRevision => 3,
            Self::EvidenceAuthority => 4,
            Self::RecoveryAuthority => 5,
        }
    }

    /// The most authoritative source among `available`.
    pub fn resolve(available: &[SourcePrecedence]) -> Option<Self> {
        available.iter().copied().min_by_key(|source| source.rank())
    }
}

/// Which source a `ChangeImpactReport` field came from (TA §87.1).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FieldProvenance {
    /// Supplied by the projector itself.
    #[default]
    Projector,
    /// Supplied by the committed `ConstructionTransaction`.
    ConstructionTransaction,
    /// Supplied by impact analysis.
    ImpactAnalysis,
    /// Supplied by the validation result.
    ValidationResult,
    /// Supplied by the preview revision.
    PreviewRevision,
    /// Supplied by the evidence authority.
    EvidenceAuthority,
    /// Supplied by the recovery authority.
    RecoveryAuthority,
}

impl FieldProvenance {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Projector => "PROJECTOR",
            Self::ConstructionTransaction => "CONSTRUCTION_TRANSACTION",
            Self::ImpactAnalysis => "IMPACT_ANALYSIS",
            Self::ValidationResult => "VALIDATION_RESULT",
            Self::PreviewRevision => "PREVIEW_REVISION",
            Self::EvidenceAuthority => "EVIDENCE_AUTHORITY",
            Self::RecoveryAuthority => "RECOVERY_AUTHORITY",
        }
    }
}

/// The canonical `ChangeImpactReport` (nirman-schemas.md §1.75).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeImpactReport {
    /// `reportId`, assigned by the projector.
    pub report_id: String,
    /// `transactionId`, from the transaction.
    pub transaction_id: String,
    /// `projectionStatus`, immutable and informational.
    pub projection_status: ProjectionStatus,
    /// `projectRevisionBefore`.
    pub project_revision_before: String,
    /// `projectRevisionAfter`.
    pub project_revision_after: String,
    /// `requirementIds`.
    pub requirement_ids: Vec<String>,
    /// `causeType`.
    pub cause_type: ChangeCauseType,
    /// `causeId`.
    pub cause_id: String,
    /// `changed`.
    pub changed: Vec<String>,
    /// `why`, a projection of `causeType`/`causeId` with no independent
    /// content. Its canonical rendering is [`ChangeImpactReport::why_for`].
    pub why: String,
    /// `files`, from the transaction's changed paths.
    pub files: Vec<String>,
    /// `runtimeEffects`, from impact analysis.
    pub runtime_effects: Vec<String>,
    /// `testsAffected`.
    pub tests_affected: Vec<String>,
    /// `testsRun`.
    pub tests_run: Vec<String>,
    /// `previewAffected`.
    pub preview_affected: Vec<String>,
    /// `evidenceInvalidated`.
    pub evidence_invalidated: Vec<String>,
    /// `evidenceRetained`.
    pub evidence_retained: Vec<String>,
    /// `verified`, from authoritative verification only.
    pub verified: Vec<String>,
    /// `unresolvedIssues`.
    pub unresolved_issues: Vec<String>,
    /// `recoveryActions`, from the recovery authority.
    pub recovery_actions: Vec<String>,
    /// `recommendedNextStep`, advisory.
    pub recommended_next_step: Option<String>,
    /// `recommendationSource`.
    pub recommendation_source: Option<String>,
    /// `recommendationBasis`.
    pub recommendation_basis: Option<String>,
    /// `requiredAuthority`.
    pub required_authority: Option<String>,
    /// `generatedAt`.
    pub generated_at: String,
    /// `projectionVersion`.
    pub projection_version: u64,
}

/// The canonical field names of `ChangeImpactReport`, in schema order.
pub const CHANGE_IMPACT_REPORT_FIELDS: [&str; 26] = [
    "reportId",
    "transactionId",
    "projectionStatus",
    "projectRevisionBefore",
    "projectRevisionAfter",
    "requirementIds",
    "causeType",
    "causeId",
    "changed",
    "why",
    "files",
    "runtimeEffects",
    "testsAffected",
    "testsRun",
    "previewAffected",
    "evidenceInvalidated",
    "evidenceRetained",
    "verified",
    "unresolvedIssues",
    "recoveryActions",
    "recommendedNextStep",
    "recommendationSource",
    "recommendationBasis",
    "requiredAuthority",
    "generatedAt",
    "projectionVersion",
];

impl ChangeImpactReport {
    /// The canonical rendering of `why` from the causal source.
    ///
    /// `why` carries no independent content (TA §87.1), so it is exactly the
    /// cause type and cause id; a report whose `why` differs is invalid.
    pub fn why_for(cause_type: ChangeCauseType, cause_id: &str) -> String {
        format!("{}:{}", cause_type.as_str(), cause_id)
    }

    /// Per-field provenance, in canonical field order (TA §87.1).
    pub fn field_provenance() -> Vec<(&'static str, FieldProvenance)> {
        vec![
            ("reportId", FieldProvenance::Projector),
            ("transactionId", FieldProvenance::ConstructionTransaction),
            ("projectionStatus", FieldProvenance::Projector),
            (
                "projectRevisionBefore",
                FieldProvenance::ConstructionTransaction,
            ),
            (
                "projectRevisionAfter",
                FieldProvenance::ConstructionTransaction,
            ),
            ("requirementIds", FieldProvenance::ConstructionTransaction),
            ("causeType", FieldProvenance::ConstructionTransaction),
            ("causeId", FieldProvenance::ConstructionTransaction),
            ("changed", FieldProvenance::ConstructionTransaction),
            ("why", FieldProvenance::Projector),
            ("files", FieldProvenance::ConstructionTransaction),
            ("runtimeEffects", FieldProvenance::ImpactAnalysis),
            ("testsAffected", FieldProvenance::ValidationResult),
            ("testsRun", FieldProvenance::ValidationResult),
            ("previewAffected", FieldProvenance::PreviewRevision),
            ("evidenceInvalidated", FieldProvenance::EvidenceAuthority),
            ("evidenceRetained", FieldProvenance::EvidenceAuthority),
            ("verified", FieldProvenance::EvidenceAuthority),
            ("unresolvedIssues", FieldProvenance::ValidationResult),
            ("recoveryActions", FieldProvenance::RecoveryAuthority),
            ("recommendedNextStep", FieldProvenance::Projector),
            ("recommendationSource", FieldProvenance::Projector),
            ("recommendationBasis", FieldProvenance::Projector),
            ("requiredAuthority", FieldProvenance::Projector),
            ("generatedAt", FieldProvenance::Projector),
            ("projectionVersion", FieldProvenance::Projector),
        ]
    }

    /// Whether the report is internally consistent and complete.
    pub fn is_valid(&self) -> bool {
        !self.report_id.trim().is_empty()
            && !self.transaction_id.trim().is_empty()
            && !self.project_revision_before.trim().is_empty()
            && !self.project_revision_after.trim().is_empty()
            && !self.generated_at.trim().is_empty()
            && self.projection_version > 0
            && self.why == Self::why_for(self.cause_type, &self.cause_id)
    }

    /// The advisory context inputs this report contributes.
    pub fn context_inputs(&self) -> ChangeContextInputs {
        ChangeContextInputs {
            transaction_id: self.transaction_id.clone(),
            project_revision_after: self.project_revision_after.clone(),
            changed_paths: dedupe(&self.files),
            requirement_ids: dedupe(&self.requirement_ids),
            evidence_invalidated: dedupe(&self.evidence_invalidated),
            tests_affected: dedupe(&self.tests_affected),
            preview_affected: dedupe(&self.preview_affected),
            unresolved_issues: self.unresolved_issues.clone(),
            recommended_next_step: self.recommended_next_step.clone(),
            required_authority: self.required_authority.clone(),
        }
    }
}

fn dedupe(values: &[String]) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for value in values {
        if !result.contains(value) {
            result.push(value.clone());
        }
    }
    result
}

/// Advisory inputs a change report contributes to context retrieval.
///
/// This is a retrieval hint set, not a second projection of the report and not
/// an authority: changed paths, requirement lineage, and invalidated evidence
/// raise the priority of what to retrieve, and nothing here can promote
/// evidence or mark work complete.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChangeContextInputs {
    /// The committed transaction.
    pub transaction_id: String,
    /// The committed project revision.
    pub project_revision_after: String,
    /// Changed repository paths.
    pub changed_paths: Vec<String>,
    /// Causal requirement ids.
    pub requirement_ids: Vec<String>,
    /// Evidence ids invalidated by the mutation.
    pub evidence_invalidated: Vec<String>,
    /// Tests affected.
    pub tests_affected: Vec<String>,
    /// Preview surfaces affected.
    pub preview_affected: Vec<String>,
    /// Unresolved issues.
    pub unresolved_issues: Vec<String>,
    /// The advisory next step.
    pub recommended_next_step: Option<String>,
    /// The authority that must act on it.
    pub required_authority: Option<String>,
}

impl ChangeContextInputs {
    /// Whether the inputs carry anything worth retrieving.
    pub fn is_empty(&self) -> bool {
        self.changed_paths.is_empty()
            && self.requirement_ids.is_empty()
            && self.evidence_invalidated.is_empty()
    }
}

/// The canonical `ChangeReportRecord` (nirman-schemas.md §1.74).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeReportRecord {
    /// `recordId`.
    pub record_id: String,
    /// `transactionId`, unique across records.
    pub transaction_id: String,
    /// `projectRevisionAfter`, the authoritative committed revision.
    pub project_revision_after: String,
    /// `status`, the authoritative lifecycle state.
    pub status: ChangeReportStatus,
    /// `report`.
    pub report: Option<ChangeImpactReport>,
    /// `failureDiagnostics`.
    pub failure_diagnostics: Option<String>,
    /// `createdAt`.
    pub created_at: String,
    /// `updatedAt`.
    pub updated_at: String,
}

/// The canonical field names of `ChangeReportRecord`, in schema order.
pub const CHANGE_REPORT_RECORD_FIELDS: [&str; 8] = [
    "recordId",
    "transactionId",
    "projectRevisionAfter",
    "status",
    "report",
    "failureDiagnostics",
    "createdAt",
    "updatedAt",
];

impl ChangeReportRecord {
    /// The initial `INCOMPLETE` obligation written atomically with the parent
    /// committed transaction (TA §87.5).
    pub fn new(
        record_id: impl Into<String>,
        transaction_id: impl Into<String>,
        project_revision_after: impl Into<String>,
        created_at: impl Into<String>,
    ) -> Self {
        let created_at = created_at.into();
        Self {
            record_id: record_id.into(),
            transaction_id: transaction_id.into(),
            project_revision_after: project_revision_after.into(),
            status: ChangeReportStatus::Incomplete,
            report: None,
            failure_diagnostics: None,
            created_at: created_at.clone(),
            updated_at: created_at,
        }
    }

    /// Whether the record supports a completion claim.
    ///
    /// Only a `COMPLETE` record whose report passes its declared validity
    /// checks may support completion (M122 exit gate).
    pub fn supports_completion(&self) -> bool {
        self.status == ChangeReportStatus::Complete
            && self
                .report
                .as_ref()
                .is_some_and(ChangeImpactReport::is_valid)
    }

    /// Attach the projected report, moving `INCOMPLETE → COMPLETE`.
    pub fn complete(
        &mut self,
        report: ChangeImpactReport,
        updated_at: impl Into<String>,
    ) -> Result<(), ChangeIntelligenceError> {
        if !self.status.can_transition_to(ChangeReportStatus::Complete) {
            return Err(ChangeIntelligenceError::InvalidStatusTransition);
        }
        if report.transaction_id != self.transaction_id
            || report.project_revision_after != self.project_revision_after
        {
            return Err(ChangeIntelligenceError::RevisionIdentityMismatch);
        }
        if !report.is_valid() {
            return Err(ChangeIntelligenceError::IncompleteReport);
        }
        self.status = ChangeReportStatus::Complete;
        self.report = Some(report);
        self.failure_diagnostics = None;
        self.updated_at = updated_at.into();
        Ok(())
    }

    /// Move `INCOMPLETE → UNRESOLVED` when authoritative inputs cannot be
    /// reconciled.
    pub fn mark_unresolved(
        &mut self,
        diagnostics: impl Into<String>,
        updated_at: impl Into<String>,
    ) -> Result<(), ChangeIntelligenceError> {
        if !self
            .status
            .can_transition_to(ChangeReportStatus::Unresolved)
        {
            return Err(ChangeIntelligenceError::InvalidStatusTransition);
        }
        self.status = ChangeReportStatus::Unresolved;
        self.failure_diagnostics = Some(diagnostics.into());
        self.updated_at = updated_at.into();
        Ok(())
    }

    /// Whether this record can be replaced by a newer projection.
    ///
    /// A `COMPLETE` report is immutable: only an `INCOMPLETE` record may still
    /// be projected.
    pub fn is_mutable(&self) -> bool {
        self.status == ChangeReportStatus::Incomplete
    }
}

/// Why a change-intelligence operation was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangeIntelligenceError {
    /// A second record for one transaction was written.
    DuplicateTransactionRecord,
    /// The requested status transition is illegal.
    InvalidStatusTransition,
    /// A complete report would have been modified.
    ImmutableCompleteReport,
    /// The nested report disagrees with the record's transaction or revision.
    RevisionIdentityMismatch,
    /// The report is missing a required field.
    IncompleteReport,
}

impl ChangeIntelligenceError {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DuplicateTransactionRecord => "DUPLICATE_TRANSACTION_RECORD",
            Self::InvalidStatusTransition => "INVALID_STATUS_TRANSITION",
            Self::ImmutableCompleteReport => "IMMUTABLE_COMPLETE_REPORT",
            Self::RevisionIdentityMismatch => "REVISION_IDENTITY_MISMATCH",
            Self::IncompleteReport => "INCOMPLETE_REPORT",
        }
    }
}

impl std::fmt::Display for ChangeIntelligenceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::error::Error for ChangeIntelligenceError {}

/// The change-intelligence store boundary (M122).
///
/// This in-memory implementation is the boundary used by tests and callers
/// that do not own the SQLite ledger. `transactionId` is unique: exactly one
/// `ChangeReportRecord` exists per committed transaction, and a second record
/// for the same transaction is rejected at write.
#[derive(Debug, Clone, Default)]
pub struct InMemoryChangeIntelligenceStore {
    by_transaction: HashMap<String, ChangeReportRecord>,
}

impl InMemoryChangeIntelligenceStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Write the initial obligation, idempotently keyed by transaction.
    ///
    /// A repeated write of an existing obligation is a no-op; a different
    /// record for the same transaction is rejected.
    pub fn insert_obligation(
        &mut self,
        record: ChangeReportRecord,
    ) -> Result<(), ChangeIntelligenceError> {
        if record.status != ChangeReportStatus::Incomplete || record.report.is_some() {
            return Err(ChangeIntelligenceError::InvalidStatusTransition);
        }
        match self.by_transaction.get(&record.transaction_id) {
            Some(existing) if existing.record_id == record.record_id => Ok(()),
            Some(_) => Err(ChangeIntelligenceError::DuplicateTransactionRecord),
            None => {
                self.by_transaction
                    .insert(record.transaction_id.clone(), record);
                Ok(())
            }
        }
    }

    /// The record for `transaction_id`.
    pub fn get(&self, transaction_id: &str) -> Option<&ChangeReportRecord> {
        self.by_transaction.get(transaction_id)
    }

    /// Complete one record with its projected report.
    pub fn complete(
        &mut self,
        transaction_id: &str,
        report: ChangeImpactReport,
        updated_at: impl Into<String>,
    ) -> Result<(), ChangeIntelligenceError> {
        let record = self
            .by_transaction
            .get_mut(transaction_id)
            .ok_or(ChangeIntelligenceError::RevisionIdentityMismatch)?;
        if !record.is_mutable() {
            return Err(ChangeIntelligenceError::ImmutableCompleteReport);
        }
        record.complete(report, updated_at)
    }

    /// Every record whose `projectRevisionAfter` is `project_revision`, in
    /// transaction-id order (revision-addressable history).
    pub fn by_project_revision(&self, project_revision: &str) -> Vec<&ChangeReportRecord> {
        let mut records: Vec<&ChangeReportRecord> = self
            .by_transaction
            .values()
            .filter(|record| record.project_revision_after == project_revision)
            .collect();
        records.sort_by(|left, right| left.transaction_id.cmp(&right.transaction_id));
        records
    }

    /// Scan for a committed transaction without a record and create exactly
    /// one `INCOMPLETE` obligation for it (TA §87.6 step 5).
    ///
    /// Safe to repeat: an existing obligation is left untouched.
    pub fn ensure_obligation(
        &mut self,
        transaction_id: &str,
        project_revision_after: &str,
        created_at: &str,
    ) -> Result<&ChangeReportRecord, ChangeIntelligenceError> {
        if !self.by_transaction.contains_key(transaction_id) {
            let record_id = format!("change-{transaction_id}");
            self.insert_obligation(ChangeReportRecord::new(
                record_id,
                transaction_id,
                project_revision_after,
                created_at,
            ))?;
        }
        self.by_transaction
            .get(transaction_id)
            .ok_or(ChangeIntelligenceError::RevisionIdentityMismatch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(
        transaction_id: &str,
        revision_before: &str,
        revision_after: &str,
    ) -> ChangeImpactReport {
        ChangeImpactReport {
            report_id: "rep1".into(),
            transaction_id: transaction_id.into(),
            projection_status: ProjectionStatus::Complete,
            project_revision_before: revision_before.into(),
            project_revision_after: revision_after.into(),
            requirement_ids: vec!["req1".into()],
            cause_type: ChangeCauseType::Requirement,
            cause_id: "req1".into(),
            changed: vec!["src/a.kt".into()],
            why: "REQUIREMENT:req1".into(),
            files: vec!["src/a.kt".into(), "src/a.kt".into()],
            runtime_effects: vec!["screen:home".into()],
            tests_affected: vec!["HomeTest".into()],
            tests_run: vec!["HomeTest".into()],
            preview_affected: vec!["preview:home".into()],
            evidence_invalidated: vec!["ev-old".into()],
            evidence_retained: vec!["ev-keep".into()],
            verified: vec!["HomeTest passed".into()],
            unresolved_issues: Vec::new(),
            recovery_actions: Vec::new(),
            recommended_next_step: Some("run regression tests".into()),
            recommendation_source: Some("ImpactAnalysis".into()),
            recommendation_basis: Some("affected tests".into()),
            required_authority: Some("ValidationAuthority".into()),
            generated_at: "t0".into(),
            projection_version: 1,
        }
    }

    #[test]
    fn report_field_list_matches_the_canonical_block() {
        assert_eq!(CHANGE_IMPACT_REPORT_FIELDS.len(), 26);
        assert_eq!(CHANGE_IMPACT_REPORT_FIELDS[0], "reportId");
        assert_eq!(CHANGE_IMPACT_REPORT_FIELDS[25], "projectionVersion");
        let mut unique = CHANGE_IMPACT_REPORT_FIELDS.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), 26, "canonical field names are unique");
        assert_eq!(CHANGE_REPORT_RECORD_FIELDS.len(), 8);
        assert_eq!(CHANGE_REPORT_RECORD_FIELDS[2], "projectRevisionAfter");
        assert_eq!(CHANGE_REPORT_RECORD_FIELDS[7], "updatedAt");
    }

    #[test]
    fn every_field_has_provenance() {
        let provenance = ChangeImpactReport::field_provenance();
        assert_eq!(provenance.len(), 26);
        for (field, source) in provenance {
            assert!(!field.is_empty());
            assert!(!source.as_str().is_empty());
        }
    }

    #[test]
    fn status_transitions_are_strictly_incomplete_first() {
        assert!(ChangeReportStatus::Incomplete.can_transition_to(ChangeReportStatus::Complete));
        assert!(ChangeReportStatus::Incomplete.can_transition_to(ChangeReportStatus::Unresolved));
        assert!(!ChangeReportStatus::Complete.can_transition_to(ChangeReportStatus::Incomplete));
        assert!(!ChangeReportStatus::Complete.can_transition_to(ChangeReportStatus::Unresolved));
        assert!(!ChangeReportStatus::Unresolved.can_transition_to(ChangeReportStatus::Complete));
    }

    #[test]
    fn a_complete_report_is_immutable() {
        let mut record = ChangeReportRecord::new("r1", "tx1", "rev2", "t0");
        record
            .complete(report("tx1", "rev1", "rev2"), "t1")
            .unwrap();
        assert!(record.supports_completion());
        assert!(!record.is_mutable());
        let error = record
            .complete(report("tx1", "rev1", "rev2"), "t2")
            .unwrap_err();
        assert_eq!(error, ChangeIntelligenceError::InvalidStatusTransition);
    }

    #[test]
    fn a_mismatched_report_is_refused() {
        let mut record = ChangeReportRecord::new("r1", "tx1", "rev2", "t0");
        assert_eq!(
            record
                .complete(report("tx2", "rev1", "rev2"), "t1")
                .unwrap_err(),
            ChangeIntelligenceError::RevisionIdentityMismatch
        );
        let mut wrong_revision = report("tx1", "rev1", "rev3");
        wrong_revision.project_revision_after = "rev3".into();
        assert_eq!(
            record.complete(wrong_revision, "t1").unwrap_err(),
            ChangeIntelligenceError::RevisionIdentityMismatch
        );
    }

    #[test]
    fn an_invalid_report_cannot_complete_a_record() {
        let mut record = ChangeReportRecord::new("r1", "tx1", "rev2", "t0");
        let mut invalid = report("tx1", "rev1", "rev2");
        invalid.why = "because".into();
        assert_eq!(
            record.complete(invalid, "t1").unwrap_err(),
            ChangeIntelligenceError::IncompleteReport
        );
    }

    #[test]
    fn an_incomplete_record_may_become_unresolved() {
        let mut record = ChangeReportRecord::new("r1", "tx1", "rev2", "t0");
        record
            .mark_unresolved("impact data unavailable", "t1")
            .unwrap();
        assert_eq!(record.status, ChangeReportStatus::Unresolved);
        assert!(!record.supports_completion());
    }

    #[test]
    fn source_precedence_resolves_deterministically() {
        assert_eq!(
            SourcePrecedence::resolve(&[
                SourcePrecedence::EvidenceAuthority,
                SourcePrecedence::ConstructionTransaction,
                SourcePrecedence::ValidationResult,
            ]),
            Some(SourcePrecedence::ConstructionTransaction)
        );
        assert_eq!(
            SourcePrecedence::resolve(&[
                SourcePrecedence::RecoveryAuthority,
                SourcePrecedence::EvidenceAuthority,
            ]),
            Some(SourcePrecedence::EvidenceAuthority)
        );
        assert_eq!(SourcePrecedence::resolve(&[]), None);
        for window in SourcePrecedence::ORDERED.windows(2) {
            assert!(window[0].rank() < window[1].rank());
        }
    }

    #[test]
    fn context_inputs_are_deduped_and_advisory() {
        let inputs = report("tx1", "rev1", "rev2").context_inputs();
        assert_eq!(inputs.changed_paths, vec!["src/a.kt"]);
        assert_eq!(inputs.requirement_ids, vec!["req1"]);
        assert_eq!(inputs.evidence_invalidated, vec!["ev-old"]);
        assert_eq!(
            inputs.recommended_next_step.as_deref(),
            Some("run regression tests")
        );
        assert!(!inputs.is_empty());
    }

    #[test]
    fn store_enforces_one_record_per_transaction() {
        let mut store = InMemoryChangeIntelligenceStore::new();
        store
            .insert_obligation(ChangeReportRecord::new("r1", "tx1", "rev2", "t0"))
            .unwrap();
        // Idempotent repeat.
        store
            .insert_obligation(ChangeReportRecord::new("r1", "tx1", "rev2", "t0"))
            .unwrap();
        // A second, different record for the same transaction is rejected.
        assert_eq!(
            store
                .insert_obligation(ChangeReportRecord::new("r2", "tx1", "rev2", "t0"))
                .unwrap_err(),
            ChangeIntelligenceError::DuplicateTransactionRecord
        );
        store
            .complete("tx1", report("tx1", "rev1", "rev2"), "t1")
            .unwrap();
        assert_eq!(store.by_project_revision("rev2").len(), 1);
        assert!(store.by_project_revision("rev1").is_empty());
    }

    #[test]
    fn recovery_scan_creates_exactly_one_obligation_idempotently() {
        let mut store = InMemoryChangeIntelligenceStore::new();
        store.ensure_obligation("tx9", "rev9", "t0").unwrap();
        store.ensure_obligation("tx9", "rev9", "t0").unwrap();
        assert_eq!(store.by_project_revision("rev9").len(), 1);
        assert_eq!(
            store.get("tx9").unwrap().status,
            ChangeReportStatus::Incomplete
        );
    }
}
