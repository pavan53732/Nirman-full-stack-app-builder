//! `ChangeIntelligenceStore`: the durable change-report ledger (BS §83;
//! technical architecture §87.5, §87.6; milestone M122).
//!
//! The atomic reporting unit is the committed `ConstructionTransaction`
//! (`MutationReportUnit = committed ConstructionTransaction`). Exactly one
//! `ChangeReportRecord` exists per committed transaction, and it may move only
//! `INCOMPLETE → COMPLETE` or `INCOMPLETE → UNRESOLVED`; a `COMPLETE` report is
//! immutable (TA §87.1).
//!
//! Storage split (the same split TA §86.2 fixes for the conversation store):
//! this crate owns durability — the SQLite rows, the unique `transactionId`
//! key, the atomic coupling of the obligation to the committed parent, and the
//! transition guards; the dependent crate `nirman-context` owns the canonical
//! `ChangeReportRecord`/`ChangeImpactReport` model and the read-only
//! `ChangeIntelligenceProjector` that produces the report. The report body is
//! stored as the canonical JSON the projector produced; this store never
//! interprets or edits it, so it cannot invent a field.
//!
//! Nothing here mutates project state, grants permission, approves evidence,
//! or marks completion: the store records what the authorities committed.

use crate::ledger::{Ledger, LedgerError, now_epoch};
use rusqlite::{OptionalExtension, TransactionBehavior, params};

/// The canonical `INCOMPLETE` status token (schema §1.74).
pub const CHANGE_REPORT_STATUS_INCOMPLETE: &str = "INCOMPLETE";
/// The canonical `COMPLETE` status token (schema §1.74).
pub const CHANGE_REPORT_STATUS_COMPLETE: &str = "COMPLETE";
/// The canonical `UNRESOLVED` status token (schema §1.74).
pub const CHANGE_REPORT_STATUS_UNRESOLVED: &str = "UNRESOLVED";

/// The durable mutation-reporting unit: the committed `ConstructionTransaction`
/// as change intelligence reads it (TA §87.1, §87.2).
///
/// Only the fields the report derives from the transaction are projected here;
/// the authoritative transaction record itself belongs to
/// `ConstructionTransactionManager` (TA §45.3). This row is written in the
/// same SQLite transaction as its `ChangeReportRecord` obligation, so a
/// committed transaction can never exist without one (TA §87.5).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommittedChangeUnitRow {
    /// `transactionId`, unique across committed units.
    pub transaction_id: String,
    /// The owning project.
    pub project_id: String,
    /// `projectRevisionBefore`.
    pub project_revision_before: String,
    /// `projectRevisionAfter`: the committed revision the report is bound to.
    pub project_revision_after: String,
    /// Causal requirement ids.
    pub requirement_ids: Vec<String>,
    /// `causeType` token.
    pub cause_type: String,
    /// `causeId`.
    pub cause_id: String,
    /// The mutation record summary (`changed`).
    pub changed: Vec<String>,
    /// The actual changed paths (`files`).
    pub files: Vec<String>,
    /// When the transaction committed.
    pub committed_at: String,
}

/// One durable `ChangeReportRecord` row (schema §1.74; TA §87.1).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChangeReportRecordRow {
    /// `recordId`.
    pub record_id: String,
    /// `transactionId`, unique.
    pub transaction_id: String,
    /// The owning project.
    pub project_id: String,
    /// `projectRevisionBefore`, copied from the committed unit.
    pub project_revision_before: String,
    /// `projectRevisionAfter`, the authoritative committed revision.
    pub project_revision_after: String,
    /// `status`: `INCOMPLETE | COMPLETE | UNRESOLVED`.
    pub status: String,
    /// `report`: the canonical `ChangeImpactReport` JSON, present only once
    /// the record is `COMPLETE`.
    pub report_json: Option<String>,
    /// `failureDiagnostics`.
    pub failure_diagnostics: Option<String>,
    /// `createdAt`.
    pub created_at: String,
    /// `updatedAt`.
    pub updated_at: String,
}

impl ChangeReportRecordRow {
    /// Whether this record may support a completion claim: only a `COMPLETE`
    /// record carrying its report (BS §83.4).
    pub fn supports_completion(&self) -> bool {
        self.status == CHANGE_REPORT_STATUS_COMPLETE
            && self
                .report_json
                .as_deref()
                .is_some_and(|report| !report.trim().is_empty())
    }

    /// Whether the record may still be projected.
    pub fn is_mutable(&self) -> bool {
        self.status == CHANGE_REPORT_STATUS_INCOMPLETE
    }
}

/// Why a change-intelligence store operation was refused.
#[derive(Debug)]
pub enum ChangeIntelligenceStoreError {
    /// The underlying ledger refused or failed.
    Ledger(LedgerError),
    /// A second record for one `transactionId` was written.
    DuplicateTransactionRecord(String),
    /// A `COMPLETE` report would have been modified.
    ImmutableCompleteReport(String),
    /// The requested status transition is illegal.
    InvalidStatusTransition {
        /// The transaction whose record was addressed.
        transaction_id: String,
        /// The status the record is in.
        status: String,
    },
    /// No committed reporting unit or record exists for the transaction.
    UnknownTransaction(String),
    /// The unit is not a committed mutation: `projectRevisionBefore` equals
    /// `projectRevisionAfter`, which is the no-op commit boundary (ADR-251).
    NoOpCommitNotReported(String),
    /// A canonical JSON payload could not be encoded or decoded.
    MalformedReportJson(String),
}

impl std::fmt::Display for ChangeIntelligenceStoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ledger(error) => write!(formatter, "ledger: {error}"),
            Self::DuplicateTransactionRecord(transaction_id) => write!(
                formatter,
                "a change report record already exists for transaction {transaction_id}"
            ),
            Self::ImmutableCompleteReport(transaction_id) => write!(
                formatter,
                "the complete change report for transaction {transaction_id} is immutable"
            ),
            Self::InvalidStatusTransition {
                transaction_id,
                status,
            } => write!(
                formatter,
                "a change report record for transaction {transaction_id} is {status} and cannot take that transition"
            ),
            Self::UnknownTransaction(transaction_id) => {
                write!(
                    formatter,
                    "no change report record for transaction {transaction_id}"
                )
            }
            Self::NoOpCommitNotReported(transaction_id) => write!(
                formatter,
                "transaction {transaction_id} is a no-op commit and mints no revision and no change report obligation"
            ),
            Self::MalformedReportJson(detail) => {
                write!(formatter, "change report JSON is malformed: {detail}")
            }
        }
    }
}

impl std::error::Error for ChangeIntelligenceStoreError {}

impl From<LedgerError> for ChangeIntelligenceStoreError {
    fn from(error: LedgerError) -> Self {
        Self::Ledger(error)
    }
}

impl From<rusqlite::Error> for ChangeIntelligenceStoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Ledger(LedgerError::Sqlite(error))
    }
}

fn encode_list(values: &[String]) -> String {
    serde_json::to_string(values).unwrap_or_else(|_| "[]".to_owned())
}

fn decode_list(text: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(text).unwrap_or_default()
}

fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<ChangeReportRecordRow> {
    Ok(ChangeReportRecordRow {
        record_id: row.get(0)?,
        transaction_id: row.get(1)?,
        project_id: row.get(2)?,
        project_revision_before: row.get(3)?,
        project_revision_after: row.get(4)?,
        status: row.get(5)?,
        report_json: row.get(6)?,
        failure_diagnostics: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

const RECORD_COLUMNS: &str = concat!(
    "record_id, transaction_id, project_id, project_revision_before, project_revision_after, ",
    "status, report, failure_diagnostics, created_at, updated_at"
);

fn row_to_unit(row: &rusqlite::Row<'_>) -> rusqlite::Result<CommittedChangeUnitRow> {
    let requirement_ids: String = row.get(4)?;
    let changed: String = row.get(7)?;
    let files: String = row.get(8)?;
    Ok(CommittedChangeUnitRow {
        transaction_id: row.get(0)?,
        project_id: row.get(1)?,
        project_revision_before: row.get(2)?,
        project_revision_after: row.get(3)?,
        requirement_ids: decode_list(&requirement_ids),
        cause_type: row.get(5)?,
        cause_id: row.get(6)?,
        changed: decode_list(&changed),
        files: decode_list(&files),
        committed_at: row.get(9)?,
    })
}

const UNIT_COLUMNS: &str = concat!(
    "transaction_id, project_id, project_revision_before, project_revision_after, ",
    "requirement_ids, cause_type, cause_id, changed, files, committed_at"
);

impl Ledger {
    /// Commit a mutation-reporting unit and its `INCOMPLETE` record obligation
    /// atomically (TA §87.5).
    ///
    /// The committed-transaction row and the initial `ChangeReportRecord`
    /// (`status: INCOMPLETE`, `report: null`) are written in one immediate
    /// SQLite transaction, so no committed transaction can exist without its
    /// record obligation and a crash after commit leaves an `INCOMPLETE`
    /// record, never a missing one (TA §87.6 step 5).
    ///
    /// A unit whose `projectRevisionBefore` equals its `projectRevisionAfter`
    /// is the no-op commit boundary of ADR-251: it mints no revision, commits
    /// nothing, and creates no obligation, so it is refused here.
    ///
    /// A repeated commit of the same `transactionId` is refused: exactly one
    /// record exists per committed transaction (`CLAUSE.CHANGE.EXACTLY_ONE_REPORT`).
    pub fn commit_change_report_unit(
        &self,
        unit: &CommittedChangeUnitRow,
        record_id: &str,
        created_at: &str,
    ) -> Result<ChangeReportRecordRow, ChangeIntelligenceStoreError> {
        if unit.project_revision_before == unit.project_revision_after {
            return Err(ChangeIntelligenceStoreError::NoOpCommitNotReported(
                unit.transaction_id.clone(),
            ));
        }
        if unit.transaction_id.trim().is_empty() || unit.project_revision_after.trim().is_empty() {
            return Err(ChangeIntelligenceStoreError::UnknownTransaction(
                unit.transaction_id.clone(),
            ));
        }
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<String> = transaction
            .query_row(
                "SELECT record_id FROM change_report_records WHERE transaction_id = ?1",
                params![unit.transaction_id],
                |row| row.get(0),
            )
            .optional()?;
        if existing.is_some() {
            return Err(ChangeIntelligenceStoreError::DuplicateTransactionRecord(
                unit.transaction_id.clone(),
            ));
        }
        transaction.execute(
            "INSERT INTO committed_change_units
                (transaction_id, project_id, project_revision_before, project_revision_after,
                 requirement_ids, cause_type, cause_id, changed, files, committed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                unit.transaction_id,
                unit.project_id,
                unit.project_revision_before,
                unit.project_revision_after,
                encode_list(&unit.requirement_ids),
                unit.cause_type,
                unit.cause_id,
                encode_list(&unit.changed),
                encode_list(&unit.files),
                unit.committed_at,
            ],
        )?;
        transaction.execute(
            "INSERT INTO change_report_records
                (record_id, transaction_id, project_id, project_revision_before, project_revision_after,
                 status, report, failure_diagnostics, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, ?7, ?7)",
            params![
                record_id,
                unit.transaction_id,
                unit.project_id,
                unit.project_revision_before,
                unit.project_revision_after,
                CHANGE_REPORT_STATUS_INCOMPLETE,
                created_at,
            ],
        )?;
        transaction.commit()?;
        Ok(ChangeReportRecordRow {
            record_id: record_id.to_owned(),
            transaction_id: unit.transaction_id.clone(),
            project_id: unit.project_id.clone(),
            project_revision_before: unit.project_revision_before.clone(),
            project_revision_after: unit.project_revision_after.clone(),
            status: CHANGE_REPORT_STATUS_INCOMPLETE.to_owned(),
            report_json: None,
            failure_diagnostics: None,
            created_at: created_at.to_owned(),
            updated_at: created_at.to_owned(),
        })
    }

    /// The committed reporting unit for `transaction_id`, if any.
    pub fn committed_change_unit(
        &self,
        transaction_id: &str,
    ) -> Result<Option<CommittedChangeUnitRow>, ChangeIntelligenceStoreError> {
        let connection = self.lock_connection();
        let sql =
            format!("SELECT {UNIT_COLUMNS} FROM committed_change_units WHERE transaction_id = ?1");
        let unit = connection
            .query_row(&sql, params![transaction_id], row_to_unit)
            .optional()?;
        Ok(unit)
    }

    /// Every committed reporting unit of a project, in commit order.
    pub fn committed_change_units_for_project(
        &self,
        project_id: &str,
    ) -> Result<Vec<CommittedChangeUnitRow>, ChangeIntelligenceStoreError> {
        let connection = self.lock_connection();
        let sql = format!(
            "SELECT {UNIT_COLUMNS} FROM committed_change_units
             WHERE project_id = ?1 ORDER BY committed_at, transaction_id"
        );
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map(params![project_id], row_to_unit)?;
        let mut units = Vec::new();
        for row in rows {
            units.push(row?);
        }
        Ok(units)
    }

    /// The `ChangeReportRecord` for `transaction_id`, if any.
    pub fn change_report_record(
        &self,
        transaction_id: &str,
    ) -> Result<Option<ChangeReportRecordRow>, ChangeIntelligenceStoreError> {
        let connection = self.lock_connection();
        let sql =
            format!("SELECT {RECORD_COLUMNS} FROM change_report_records WHERE transaction_id = ?1");
        let record = connection
            .query_row(&sql, params![transaction_id], row_to_record)
            .optional()?;
        Ok(record)
    }

    /// Every record bound to a committed project revision, in transaction-id
    /// order (revision-addressable history, TA §87.5).
    pub fn change_report_records_for_revision(
        &self,
        project_id: &str,
        project_revision: &str,
    ) -> Result<Vec<ChangeReportRecordRow>, ChangeIntelligenceStoreError> {
        let connection = self.lock_connection();
        let sql = format!(
            "SELECT {RECORD_COLUMNS} FROM change_report_records
             WHERE project_id = ?1 AND project_revision_after = ?2
             ORDER BY transaction_id"
        );
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map(params![project_id, project_revision], row_to_record)?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }

    /// Every record of a project still awaiting projection (`INCOMPLETE`), in
    /// creation order.
    pub fn incomplete_change_report_records(
        &self,
        project_id: &str,
    ) -> Result<Vec<ChangeReportRecordRow>, ChangeIntelligenceStoreError> {
        let connection = self.lock_connection();
        let sql = format!(
            "SELECT {RECORD_COLUMNS} FROM change_report_records
             WHERE project_id = ?1 AND status = ?2 ORDER BY created_at, transaction_id"
        );
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map(
            params![project_id, CHANGE_REPORT_STATUS_INCOMPLETE],
            row_to_record,
        )?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }

    /// Committed units of a project that carry no `ChangeReportRecord`
    /// (TA §87.6 step 5 recovery scan).
    ///
    /// With the atomic obligation of TA §87.5 this should stay empty; a row
    /// found here is a legacy or damaged ledger and recovery creates exactly
    /// one `INCOMPLETE` record for it.
    pub fn committed_change_units_without_record(
        &self,
        project_id: &str,
    ) -> Result<Vec<CommittedChangeUnitRow>, ChangeIntelligenceStoreError> {
        let connection = self.lock_connection();
        let sql = format!(
            "SELECT {UNIT_COLUMNS} FROM committed_change_units unit
             WHERE unit.project_id = ?1
               AND NOT EXISTS (
                   SELECT 1 FROM change_report_records record
                   WHERE record.transaction_id = unit.transaction_id
               )
             ORDER BY unit.committed_at, unit.transaction_id"
        );
        let mut statement = connection.prepare(&sql)?;
        let rows = statement.query_map(params![project_id], row_to_unit)?;
        let mut units = Vec::new();
        for row in rows {
            units.push(row?);
        }
        Ok(units)
    }

    /// Create exactly one `INCOMPLETE` record for a committed unit that lacks
    /// one, idempotently keyed by `transactionId` (TA §87.6 step 5).
    ///
    /// Safe to repeat: an existing record is returned untouched and no second
    /// record is ever inserted.
    pub fn ensure_change_report_obligation(
        &self,
        transaction_id: &str,
        created_at: &str,
    ) -> Result<ChangeReportRecordRow, ChangeIntelligenceStoreError> {
        if let Some(existing) = self.change_report_record(transaction_id)? {
            return Ok(existing);
        }
        let unit = self.committed_change_unit(transaction_id)?.ok_or_else(|| {
            ChangeIntelligenceStoreError::UnknownTransaction(transaction_id.to_owned())
        })?;
        let record_id = default_record_id(transaction_id);
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "INSERT OR IGNORE INTO change_report_records
                (record_id, transaction_id, project_id, project_revision_before, project_revision_after,
                 status, report, failure_diagnostics, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, ?7, ?7)",
            params![
                record_id,
                unit.transaction_id,
                unit.project_id,
                unit.project_revision_before,
                unit.project_revision_after,
                CHANGE_REPORT_STATUS_INCOMPLETE,
                created_at,
            ],
        )?;
        transaction.commit()?;
        drop(connection);
        self.change_report_record(transaction_id)?.ok_or_else(|| {
            ChangeIntelligenceStoreError::UnknownTransaction(transaction_id.to_owned())
        })
    }

    /// Move an `INCOMPLETE` record to `COMPLETE` with its projected report.
    ///
    /// The transition is guarded in SQL: only a record still `INCOMPLETE` is
    /// updated, so a concurrent or repeated completion can never rewrite a
    /// `COMPLETE` report.
    pub fn complete_change_report(
        &self,
        transaction_id: &str,
        report_json: &str,
        updated_at: &str,
    ) -> Result<ChangeReportRecordRow, ChangeIntelligenceStoreError> {
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "UPDATE change_report_records
             SET status = ?1, report = ?2, failure_diagnostics = NULL, updated_at = ?3
             WHERE transaction_id = ?4 AND status = ?5
               AND project_revision_after <> project_revision_before",
            params![
                CHANGE_REPORT_STATUS_COMPLETE,
                report_json,
                updated_at,
                transaction_id,
                CHANGE_REPORT_STATUS_INCOMPLETE,
            ],
        )?;
        if changed == 0 {
            let current: Option<String> = transaction
                .query_row(
                    "SELECT status FROM change_report_records WHERE transaction_id = ?1",
                    params![transaction_id],
                    |row| row.get(0),
                )
                .optional()?;
            return match current.as_deref() {
                None => Err(ChangeIntelligenceStoreError::UnknownTransaction(
                    transaction_id.to_owned(),
                )),
                Some(CHANGE_REPORT_STATUS_COMPLETE) => {
                    Err(ChangeIntelligenceStoreError::ImmutableCompleteReport(
                        transaction_id.to_owned(),
                    ))
                }
                Some(status) => Err(ChangeIntelligenceStoreError::InvalidStatusTransition {
                    transaction_id: transaction_id.to_owned(),
                    status: status.to_owned(),
                }),
            };
        }
        transaction.commit()?;
        drop(connection);
        self.change_report_record(transaction_id)?.ok_or_else(|| {
            ChangeIntelligenceStoreError::UnknownTransaction(transaction_id.to_owned())
        })
    }

    /// Move an `INCOMPLETE` record to `UNRESOLVED` with failure diagnostics.
    pub fn mark_change_report_unresolved(
        &self,
        transaction_id: &str,
        diagnostics: &str,
        updated_at: &str,
    ) -> Result<ChangeReportRecordRow, ChangeIntelligenceStoreError> {
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "UPDATE change_report_records
             SET status = ?1, failure_diagnostics = ?2, updated_at = ?3
             WHERE transaction_id = ?4 AND status = ?5",
            params![
                CHANGE_REPORT_STATUS_UNRESOLVED,
                diagnostics,
                updated_at,
                transaction_id,
                CHANGE_REPORT_STATUS_INCOMPLETE,
            ],
        )?;
        if changed == 0 {
            let current: Option<String> = transaction
                .query_row(
                    "SELECT status FROM change_report_records WHERE transaction_id = ?1",
                    params![transaction_id],
                    |row| row.get(0),
                )
                .optional()?;
            return match current.as_deref() {
                None => Err(ChangeIntelligenceStoreError::UnknownTransaction(
                    transaction_id.to_owned(),
                )),
                Some(CHANGE_REPORT_STATUS_COMPLETE) => {
                    Err(ChangeIntelligenceStoreError::ImmutableCompleteReport(
                        transaction_id.to_owned(),
                    ))
                }
                Some(status) => Err(ChangeIntelligenceStoreError::InvalidStatusTransition {
                    transaction_id: transaction_id.to_owned(),
                    status: status.to_owned(),
                }),
            };
        }
        transaction.commit()?;
        drop(connection);
        self.change_report_record(transaction_id)?.ok_or_else(|| {
            ChangeIntelligenceStoreError::UnknownTransaction(transaction_id.to_owned())
        })
    }

    /// Record projector failure diagnostics on a record that stays
    /// `INCOMPLETE` (TA §87.6 step 2).
    ///
    /// The parent transaction is untouched: a projector failure never rolls
    /// back or fails the committed transaction.
    pub fn annotate_incomplete_change_report(
        &self,
        transaction_id: &str,
        diagnostics: &str,
        updated_at: &str,
    ) -> Result<ChangeReportRecordRow, ChangeIntelligenceStoreError> {
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "UPDATE change_report_records
             SET failure_diagnostics = ?1, updated_at = ?2
             WHERE transaction_id = ?3 AND status = ?4",
            params![
                diagnostics,
                updated_at,
                transaction_id,
                CHANGE_REPORT_STATUS_INCOMPLETE,
            ],
        )?;
        if changed == 0 {
            let current: Option<String> = transaction
                .query_row(
                    "SELECT status FROM change_report_records WHERE transaction_id = ?1",
                    params![transaction_id],
                    |row| row.get(0),
                )
                .optional()?;
            return match current.as_deref() {
                None => Err(ChangeIntelligenceStoreError::UnknownTransaction(
                    transaction_id.to_owned(),
                )),
                Some(CHANGE_REPORT_STATUS_COMPLETE) => {
                    Err(ChangeIntelligenceStoreError::ImmutableCompleteReport(
                        transaction_id.to_owned(),
                    ))
                }
                Some(status) => Err(ChangeIntelligenceStoreError::InvalidStatusTransition {
                    transaction_id: transaction_id.to_owned(),
                    status: status.to_owned(),
                }),
            };
        }
        transaction.commit()?;
        drop(connection);
        self.change_report_record(transaction_id)?.ok_or_else(|| {
            ChangeIntelligenceStoreError::UnknownTransaction(transaction_id.to_owned())
        })
    }

    /// The record id the store assigns to a transaction's obligation.
    pub fn default_record_id(transaction_id: &str) -> String {
        default_record_id(transaction_id)
    }
}

/// The deterministic record id of a transaction's `ChangeReportRecord`.
pub fn default_record_id(transaction_id: &str) -> String {
    format!("change-report:{transaction_id}")
}

/// A `RecoveryAuthority`-owned reconstruction job for one transaction
/// (BS §83.2 step 3; TA §87.6).
///
/// It is a durable, idempotent unit of recovery work keyed by `transactionId`,
/// not a component, authority, or service with decision rights of its own; it
/// commits only through `RecoveryAuthority` (TA §57.12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeIntelligenceRecoveryJob {
    /// The job identity, deterministic in the transaction id.
    pub job_id: String,
    /// The transaction whose report is to be reconstructed.
    pub transaction_id: String,
    /// The owning project.
    pub project_id: String,
    /// Why the job was scheduled.
    pub reason: ChangeRecoveryReason,
}

/// Why `RecoveryAuthority` scheduled a reconstruction job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangeRecoveryReason {
    /// Projection failed or never ran: the record is `INCOMPLETE`.
    IncompleteReport,
    /// A committed transaction was found with no record obligation at all and
    /// recovery created exactly one `INCOMPLETE` record for it.
    MissingObligation,
}

impl ChangeRecoveryReason {
    /// The canonical token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IncompleteReport => "INCOMPLETE_REPORT",
            Self::MissingObligation => "MISSING_OBLIGATION",
        }
    }
}

/// Schedule reconstruction jobs for a project, creating any missing obligation
/// first (TA §87.6 step 5).
///
/// The scan is safe to repeat: a committed transaction without a record gets
/// exactly one `INCOMPLETE` record, an existing record is untouched, and a
/// repeated scan returns the same job set without creating a duplicate.
pub fn schedule_change_recovery(
    ledger: &Ledger,
    project_id: &str,
    now: &str,
) -> Result<Vec<ChangeIntelligenceRecoveryJob>, ChangeIntelligenceStoreError> {
    let missing = ledger.committed_change_units_without_record(project_id)?;
    let mut missing_ids: Vec<String> = Vec::with_capacity(missing.len());
    for unit in &missing {
        ledger.ensure_change_report_obligation(&unit.transaction_id, now)?;
        missing_ids.push(unit.transaction_id.clone());
    }
    let mut jobs = Vec::with_capacity(missing_ids.len());
    for transaction_id in &missing_ids {
        jobs.push(ChangeIntelligenceRecoveryJob {
            job_id: format!("change-recovery:{transaction_id}"),
            transaction_id: transaction_id.clone(),
            project_id: project_id.to_owned(),
            reason: ChangeRecoveryReason::MissingObligation,
        });
    }
    // The obligation just created is INCOMPLETE, but its transaction already
    // carries its one job from this scan: one job per transactionId.
    for record in ledger.incomplete_change_report_records(project_id)? {
        if missing_ids.iter().any(|id| id == &record.transaction_id) {
            continue;
        }
        jobs.push(ChangeIntelligenceRecoveryJob {
            job_id: format!("change-recovery:{}", record.transaction_id),
            transaction_id: record.transaction_id,
            project_id: project_id.to_owned(),
            reason: ChangeRecoveryReason::IncompleteReport,
        });
    }
    Ok(jobs)
}

/// The ledger's current time as a canonical timestamp string, for callers that
/// do not carry their own clock.
pub fn ledger_timestamp() -> String {
    format!("epoch:{}", now_epoch())
}
