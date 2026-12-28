//! `ConstructionTransactionManager`: the committed construction transaction
//! authority (TA §45.3, §36.5; ADR-160).
//!
//! A committed construction transaction is the atomic mutation-reporting unit
//! (`MutationReportUnit = committed ConstructionTransaction`, TA §87.1). Its
//! commit writes the committed-unit row and the initial `INCOMPLETE`
//! `ChangeReportRecord` obligation in one durable step through the
//! `ChangeIntelligenceStore` rows. A no-op transaction (revision before equal
//! to revision after) commits nothing and mints no obligation (ADR-251).

use crate::change_intelligence::{
    ChangeIntelligenceStoreError, ChangeReportRecordRow, CommittedChangeUnitRow, default_record_id,
};
use crate::ledger::Ledger;

/// A construction transaction proposed for commit.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConstructionTransaction {
    /// `transactionId`, unique across committed transactions.
    pub transaction_id: String,
    /// The owning project.
    pub project_id: String,
    /// The task whose mutation the transaction commits.
    pub task_id: String,
    /// The project revision the transaction started from.
    pub project_revision_before: String,
    /// The committed project revision the transaction mints.
    pub project_revision_after: String,
    /// Causal requirement, goal, or directive ids.
    pub requirement_ids: Vec<String>,
    /// `causeType` token: `REQUIREMENT | GOAL | DIRECTIVE | REPAIR_CAUSE | APPROVED_ACTION`.
    pub cause_type: String,
    /// `causeId`.
    pub cause_id: String,
    /// The mutation record summary (`changed`).
    pub changed: Vec<String>,
    /// The actual changed paths (`files`).
    pub files: Vec<String>,
    /// When the transaction commits.
    pub committed_at: String,
}

/// The only committer of construction transactions (TA §45.3).
#[derive(Clone, Copy)]
pub struct ConstructionTransactionManager<'a> {
    ledger: &'a Ledger,
}

impl<'a> ConstructionTransactionManager<'a> {
    /// Bind the manager to the execution ledger that owns durability.
    pub fn new(ledger: &'a Ledger) -> Self {
        Self { ledger }
    }

    /// Commit `transaction` as its reporting unit and initial `INCOMPLETE`
    /// `ChangeReportRecord` obligation in one durable step (TA §87.5).
    ///
    /// # Errors
    /// [`ChangeIntelligenceStoreError`] when the transaction is the no-op
    /// commit boundary (ADR-251), names an empty transaction or revision, or
    /// repeats an already-committed transaction.
    pub fn commit(
        &self,
        transaction: &ConstructionTransaction,
    ) -> Result<ChangeReportRecordRow, ChangeIntelligenceStoreError> {
        let unit = CommittedChangeUnitRow {
            transaction_id: transaction.transaction_id.clone(),
            project_id: transaction.project_id.clone(),
            project_revision_before: transaction.project_revision_before.clone(),
            project_revision_after: transaction.project_revision_after.clone(),
            requirement_ids: transaction.requirement_ids.clone(),
            cause_type: transaction.cause_type.clone(),
            cause_id: transaction.cause_id.clone(),
            changed: transaction.changed.clone(),
            files: transaction.files.clone(),
            committed_at: transaction.committed_at.clone(),
        };
        self.ledger.commit_change_report_unit(
            &unit,
            &default_record_id(&transaction.transaction_id),
            &transaction.committed_at,
        )
    }
}
