//! Strategy history, failure fingerprinting, and recovery-first continuation
//! (TA §18, §28.1; SCHEMAS §2.14 `RecoveryAttempt`; milestones M16 and M123).
//!
//! The recovery planner keeps a durable strategy history so it can reject a
//! new attempt that is substantially identical to a previous failed one and
//! change the context mode, worker role, model profile, implementation
//! approach, or test strategy before resuming (TA §18). Exhaustion of
//! materially equivalent attempts never terminates the goal: it selects a
//! strategy transformation, delegation, backtracking, branching, or
//! escalation (BS §27.10; M123).

use crate::ledger::{Ledger, LedgerError, append_event, json_decode_error, next_sequence};
use serde::{Deserialize, Serialize};

/// `RecoveryAttempt.outcome` (SCHEMAS §2.14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RecoveryOutcome {
    /// The strategy resolved the failure.
    Success,
    /// The strategy made progress without resolving the failure.
    Partial,
    /// The strategy did not help.
    Failure,
    /// The attempt was escalated to a decision.
    Escalated,
}

impl RecoveryOutcome {
    /// Every member of the closed set.
    pub const ALL: [Self; 4] = [Self::Success, Self::Partial, Self::Failure, Self::Escalated];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "SUCCESS",
            Self::Partial => "PARTIAL",
            Self::Failure => "FAILURE",
            Self::Escalated => "ESCALATED",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|outcome| outcome.as_str() == token)
    }

    /// Whether the strategy left the failure unresolved.
    pub fn is_unresolved(self) -> bool {
        matches!(self, Self::Failure | Self::Escalated)
    }
}

/// `RecoveryAttempt.continuationDecision` (SCHEMAS §2.14).
///
/// Each value has exactly one legal precondition set; [`Self::is_legal_for`]
/// encodes the table of SCHEMAS §2.14.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ContinuationDecision {
    /// New evidence or a materially different strategy; the requirement can
    /// advance.
    Continue,
    /// A different review or specialist role is required (TA §28.1 level 6).
    Delegate,
    /// Return to a known-good checkpoint (TA §28.1 level 4).
    Backtrack,
    /// An isolated alternative solution (TA §28.1 level 7).
    Branch,
    /// Record `USER_REQUIRED` or `BLOCKED`; independent work continues
    /// (TA §28.1 levels 8 and 9).
    Escalate,
    /// The attempt records one of the five goal-level terminal conditions of
    /// BS §27.10, and only that.
    Terminate,
}

impl ContinuationDecision {
    /// Every member of the closed set.
    pub const ALL: [Self; 6] = [
        Self::Continue,
        Self::Delegate,
        Self::Backtrack,
        Self::Branch,
        Self::Escalate,
        Self::Terminate,
    ];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Continue => "CONTINUE",
            Self::Delegate => "DELEGATE",
            Self::Backtrack => "BACKTRACK",
            Self::Branch => "BRANCH",
            Self::Escalate => "ESCALATE",
            Self::Terminate => "TERMINATE",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|decision| decision.as_str() == token)
    }

    /// Whether this decision is legal for `attempt` with the given goal-level
    /// terminal condition (a BS §27.10 condition number `1..=5`).
    ///
    /// `TERMINATE` is legal only when a terminal condition is recorded, and no
    /// other decision may claim one. A `TERMINATE` chosen because attempts were
    /// exhausted, a provider failed, a capability is missing, a human decision
    /// is needed, or a retry bound was reached is a defect, not a recovery.
    pub fn is_legal_for(self, attempt: &RecoveryAttempt, terminal_condition: Option<u8>) -> bool {
        match self {
            Self::Continue => {
                terminal_condition.is_none()
                    && (attempt.produced_new_evidence()
                        || !attempt.strategy_description.trim().is_empty())
            }
            Self::Delegate => terminal_condition.is_none() && attempt.recovery_level == 6,
            Self::Backtrack => {
                terminal_condition.is_none()
                    && attempt.recovery_level == 4
                    && attempt
                        .checkpoint_id
                        .as_deref()
                        .is_some_and(|checkpoint| !checkpoint.trim().is_empty())
            }
            Self::Branch => terminal_condition.is_none() && attempt.recovery_level == 7,
            Self::Escalate => {
                terminal_condition.is_none() && matches!(attempt.recovery_level, 8 | 9)
            }
            Self::Terminate => {
                terminal_condition.is_some_and(|condition| (1..=5).contains(&condition))
            }
        }
    }
}

/// `RecoveryAttempt` (SCHEMAS §2.14), field for field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryAttempt {
    /// Attempt identity.
    pub attempt_id: String,
    /// Owning task.
    pub task_id: String,
    /// Stable fingerprint of the failure this attempt addresses.
    pub failure_fingerprint: String,
    /// Stable fingerprint of the strategy this attempt applies.
    pub strategy_fingerprint: String,
    /// Recovery-ladder level (TA §28.1), 0 through 9.
    pub recovery_level: u8,
    /// Checkpoint restored, when the attempt backtracked.
    pub checkpoint_id: Option<String>,
    /// Whether a checkpoint was actually restored.
    pub checkpoint_restored: bool,
    /// Human-readable strategy.
    pub strategy_description: String,
    /// Worker role the strategy uses.
    pub worker_role: String,
    /// Model profile the strategy uses.
    pub model_profile: String,
    /// Actions taken.
    pub actions_taken: Vec<String>,
    /// Evidence before the attempt.
    pub evidence_before: Vec<String>,
    /// Evidence after the attempt.
    pub evidence_after: Vec<String>,
    /// Outcome.
    pub outcome: RecoveryOutcome,
    /// The next strategy the planner intends.
    pub next_strategy: Option<String>,
    /// The continuation decision.
    pub continuation_decision: ContinuationDecision,
    /// Validation result reference.
    pub validation_result: Option<String>,
    /// Creation time, epoch seconds.
    pub created_at: u64,
}

impl RecoveryAttempt {
    /// Whether the attempt produced any new evidence.
    pub fn produced_new_evidence(&self) -> bool {
        self.evidence_after
            .iter()
            .any(|evidence| !self.evidence_before.contains(evidence))
    }

    /// Validate the attempt against SCHEMAS §2.14.
    ///
    /// `terminal_condition` is the BS §27.10 goal-level condition number the
    /// attempt records, required exactly when the decision is `TERMINATE`.
    pub fn validate(&self, terminal_condition: Option<u8>) -> Result<(), LedgerError> {
        if self.attempt_id.is_empty() {
            return Err(LedgerError::InvalidContinuationDecision {
                decision: self.continuation_decision.as_str().to_owned(),
                reason: "the attempt has no identity".into(),
            });
        }
        if self.failure_fingerprint.is_empty() || self.strategy_fingerprint.is_empty() {
            return Err(LedgerError::InvalidContinuationDecision {
                decision: self.continuation_decision.as_str().to_owned(),
                reason: "failure and strategy fingerprints are required".into(),
            });
        }
        if self.recovery_level > 9 {
            return Err(LedgerError::InvalidContinuationDecision {
                decision: self.continuation_decision.as_str().to_owned(),
                reason: format!(
                    "recovery level {} is outside the TA §28.1 ladder 0 through 9",
                    self.recovery_level
                ),
            });
        }
        if !self
            .continuation_decision
            .is_legal_for(self, terminal_condition)
        {
            let reason = match self.continuation_decision {
                ContinuationDecision::Terminate => {
                    "TERMINATE requires one of the five BS §27.10 goal-level terminal conditions"
                        .to_owned()
                }
                decision => format!(
                    "{} is not legal at recovery level {} with terminal condition {terminal_condition:?}",
                    decision.as_str(),
                    self.recovery_level
                ),
            };
            return Err(LedgerError::InvalidContinuationDecision {
                decision: self.continuation_decision.as_str().to_owned(),
                reason,
            });
        }
        Ok(())
    }
}

/// The durable strategy history of the recovery planner.
pub struct StrategyHistory<'a> {
    ledger: &'a Ledger,
}

impl<'a> StrategyHistory<'a> {
    /// Create a strategy history over `ledger`.
    pub fn new(ledger: &'a Ledger) -> Self {
        Self { ledger }
    }

    /// Record one attempt.
    ///
    /// Re-recording the same attempt id with the same body is idempotent; a
    /// different body under the same id is a conflict and changes nothing.
    pub fn record(
        &self,
        attempt: &RecoveryAttempt,
        terminal_condition: Option<u8>,
    ) -> Result<RecoveryAttempt, LedgerError> {
        attempt.validate(terminal_condition)?;
        let body = serde_json::to_string(attempt).map_err(crate::ledger::json_encode_error)?;
        let mut connection = self.ledger.lock_connection();
        let transaction = connection.transaction()?;
        let existing: Option<String> = transaction
            .query_row(
                "SELECT body FROM recovery_attempts WHERE attempt_id = ?1",
                rusqlite::params![attempt.attempt_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(existing) = existing {
            if existing == body {
                return Ok(attempt.clone());
            }
            return Err(LedgerError::IdempotencyConflict(attempt.attempt_id.clone()));
        }
        if attempt.continuation_decision == ContinuationDecision::Continue
            && !attempt.produced_new_evidence()
        {
            let mut statement = transaction.prepare(
                "SELECT body FROM recovery_attempts WHERE task_id = ?1 ORDER BY created_at, attempt_id",
            )?;
            let rows = statement.query_map(rusqlite::params![attempt.task_id], |row| {
                row.get::<_, String>(0)
            })?;
            let mut repeated_unresolved = false;
            for prior_body in rows {
                let prior: RecoveryAttempt =
                    serde_json::from_str(&prior_body?).map_err(json_decode_error)?;
                if prior.outcome.is_unresolved()
                    && prior.strategy_fingerprint == attempt.strategy_fingerprint
                {
                    repeated_unresolved = true;
                    break;
                }
            }
            drop(statement);
            if repeated_unresolved {
                return Err(LedgerError::InvalidContinuationDecision {
                    decision: attempt.continuation_decision.as_str().to_owned(),
                    reason: "CONTINUE requires new evidence or a materially different strategy"
                        .into(),
                });
            }
        }
        transaction.execute(
            "INSERT INTO recovery_attempts
                (attempt_id, task_id, failure_fingerprint, strategy_fingerprint, recovery_level,
                 checkpoint_id, checkpoint_restored, outcome, continuation_decision, created_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            rusqlite::params![
                attempt.attempt_id,
                attempt.task_id,
                attempt.failure_fingerprint,
                attempt.strategy_fingerprint,
                i64::from(attempt.recovery_level),
                attempt.checkpoint_id,
                attempt.checkpoint_restored as i64,
                attempt.outcome.as_str(),
                attempt.continuation_decision.as_str(),
                attempt.created_at as i64,
                body,
            ],
        )?;
        let project_id: String = transaction.query_row(
            "SELECT project_id FROM tasks WHERE task_id = ?1",
            rusqlite::params![attempt.task_id],
            |row| row.get(0),
        )?;
        append_event(
            &transaction,
            &project_id,
            next_sequence(&transaction, &project_id)?,
            "recovery.attempt_recorded",
            Some(&attempt.task_id),
            &serde_json::json!({
                "attemptId": attempt.attempt_id,
                "failureFingerprint": attempt.failure_fingerprint,
                "strategyFingerprint": attempt.strategy_fingerprint,
                "recoveryLevel": attempt.recovery_level,
                "outcome": attempt.outcome.as_str(),
                "continuationDecision": attempt.continuation_decision.as_str(),
                "terminalCondition": terminal_condition,
            }),
            attempt.created_at,
        )?;
        transaction.commit()?;
        Ok(attempt.clone())
    }

    /// Every attempt of a task, oldest first.
    pub fn attempts_for_task(&self, task_id: &str) -> Result<Vec<RecoveryAttempt>, LedgerError> {
        let connection = self.ledger.lock_connection();
        let mut statement = connection.prepare(
            "SELECT body FROM recovery_attempts WHERE task_id = ?1 ORDER BY created_at, attempt_id",
        )?;
        let rows =
            statement.query_map(rusqlite::params![task_id], |row| row.get::<_, String>(0))?;
        let mut attempts = Vec::new();
        for row in rows {
            attempts.push(serde_json::from_str(&row?).map_err(json_decode_error)?);
        }
        Ok(attempts)
    }

    /// The most recent attempt of a task.
    pub fn latest_attempt(&self, task_id: &str) -> Result<Option<RecoveryAttempt>, LedgerError> {
        Ok(self.attempts_for_task(task_id)?.pop())
    }

    /// How many unresolved attempts already used `strategy_fingerprint`.
    pub fn failed_strategy_count(
        &self,
        task_id: &str,
        strategy_fingerprint: &str,
    ) -> Result<usize, LedgerError> {
        Ok(self
            .attempts_for_task(task_id)?
            .into_iter()
            .filter(|attempt| {
                attempt.outcome.is_unresolved()
                    && attempt.strategy_fingerprint == strategy_fingerprint
            })
            .count())
    }

    /// Whether a strategy is a repeated variation of one that already failed.
    pub fn is_duplicate_strategy(
        &self,
        task_id: &str,
        strategy_fingerprint: &str,
    ) -> Result<bool, LedgerError> {
        Ok(self.failed_strategy_count(task_id, strategy_fingerprint)? > 0)
    }

    /// Whether a strategy is materially different from every failed one.
    pub fn is_materially_different(
        &self,
        task_id: &str,
        strategy_fingerprint: &str,
    ) -> Result<bool, LedgerError> {
        Ok(!self.is_duplicate_strategy(task_id, strategy_fingerprint)?)
    }

    /// The continuation to plan next, never `TERMINATE` from exhaustion.
    ///
    /// `known_good_available` says whether the task has a restorable
    /// checkpoint. Exhaustion of materially equivalent attempts transforms the
    /// strategy: backtrack when a known-good state exists, otherwise escalate
    /// for a decision. It never ends the goal (BS §27.10; M123).
    pub fn recommend_continuation(
        &self,
        task_id: &str,
        known_good_available: bool,
    ) -> Result<ContinuationDecision, LedgerError> {
        let Some(last) = self.latest_attempt(task_id)? else {
            return Ok(ContinuationDecision::Continue);
        };
        if !last.outcome.is_unresolved() {
            return Ok(ContinuationDecision::Continue);
        }
        let repeats = self.failed_strategy_count(task_id, &last.strategy_fingerprint)?;
        if repeats >= 2 || last.recovery_level >= 9 {
            return Ok(if known_good_available {
                ContinuationDecision::Backtrack
            } else if last.recovery_level >= 9 {
                ContinuationDecision::Escalate
            } else {
                ContinuationDecision::Branch
            });
        }
        if last.recovery_level >= 8 {
            return Ok(ContinuationDecision::Escalate);
        }
        if last.recovery_level >= 7 {
            return Ok(ContinuationDecision::Branch);
        }
        if last.recovery_level >= 6 {
            return Ok(ContinuationDecision::Delegate);
        }
        Ok(ContinuationDecision::Continue)
    }
}

use rusqlite::OptionalExtension;

#[cfg(test)]
mod tests {
    use super::*;

    fn attempt(id: &str, level: u8, decision: ContinuationDecision) -> RecoveryAttempt {
        RecoveryAttempt {
            attempt_id: id.to_owned(),
            task_id: "t".to_owned(),
            failure_fingerprint: "failure:compile-missing-import".to_owned(),
            strategy_fingerprint: "strategy:add-import".to_owned(),
            recovery_level: level,
            checkpoint_id: None,
            checkpoint_restored: false,
            strategy_description: "add the missing import".to_owned(),
            worker_role: "Implementation Worker".to_owned(),
            model_profile: "balanced".to_owned(),
            actions_taken: vec!["edit Main.kt".to_owned()],
            evidence_before: vec!["ev-1".to_owned()],
            evidence_after: vec!["ev-2".to_owned()],
            outcome: RecoveryOutcome::Failure,
            next_strategy: Some("inspect the dependency graph".to_owned()),
            continuation_decision: decision,
            validation_result: None,
            created_at: 10,
        }
    }

    #[test]
    fn terminate_needs_a_goal_level_terminal_condition() {
        let terminating = attempt("a-1", 9, ContinuationDecision::Terminate);
        assert!(terminating.validate(None).is_err());
        assert!(terminating.validate(Some(0)).is_err());
        assert!(terminating.validate(Some(6)).is_err());
        for condition in 1..=5 {
            assert!(terminating.validate(Some(condition)).is_ok());
        }
        let continuing = attempt("a-2", 1, ContinuationDecision::Continue);
        assert!(
            continuing.validate(Some(1)).is_err(),
            "only TERMINATE may claim a terminal condition"
        );
    }

    #[test]
    fn ladder_levels_gate_the_continuation_decision() {
        for (level, decision, legal) in [
            (3, ContinuationDecision::Backtrack, false),
            (4, ContinuationDecision::Backtrack, false), // needs a checkpoint id
            (6, ContinuationDecision::Delegate, true),
            (5, ContinuationDecision::Delegate, false),
            (7, ContinuationDecision::Branch, true),
            (8, ContinuationDecision::Escalate, true),
            (7, ContinuationDecision::Escalate, false),
        ] {
            let mut record = attempt("a", level, decision);
            if decision == ContinuationDecision::Backtrack {
                record.checkpoint_id = None;
            }
            assert_eq!(
                record.validate(None).is_ok(),
                legal,
                "{decision:?} at level {level}"
            );
        }
    }

    #[test]
    fn continuation_decisions_require_exact_recovery_levels() {
        for (level, decision, legal) in [
            (5, ContinuationDecision::Delegate, false),
            (6, ContinuationDecision::Delegate, true),
            (7, ContinuationDecision::Delegate, false),
            (4, ContinuationDecision::Backtrack, true),
            (5, ContinuationDecision::Backtrack, false),
            (6, ContinuationDecision::Branch, false),
            (7, ContinuationDecision::Branch, true),
            (8, ContinuationDecision::Branch, false),
            (7, ContinuationDecision::Escalate, false),
            (8, ContinuationDecision::Escalate, true),
            (9, ContinuationDecision::Escalate, true),
        ] {
            let mut record = attempt("a", level, decision);
            if decision == ContinuationDecision::Backtrack {
                record.checkpoint_id = Some("cp-1".to_owned());
            }
            assert_eq!(
                record.validate(None).is_ok(),
                legal,
                "{decision:?} at exact level {level}"
            );
        }
        assert!(
            attempt("a", 10, ContinuationDecision::Continue)
                .validate(None)
                .is_err(),
            "a recovery level outside the ladder is rejected"
        );
    }

    #[test]
    fn continue_requires_new_evidence_or_a_materially_different_strategy() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let history = StrategyHistory::new(&ledger);

        let mut first = attempt("a-1", 1, ContinuationDecision::Continue);
        first.evidence_after = first.evidence_before.clone();
        history.record(&first, None).expect("a new strategy");

        let mut repeated = attempt("a-2", 1, ContinuationDecision::Continue);
        repeated.evidence_after = repeated.evidence_before.clone();
        repeated.strategy_fingerprint = first.strategy_fingerprint.clone();
        repeated.strategy_description = first.strategy_description.clone();
        let error = history
            .record(&repeated, None)
            .expect_err("repeated strategy without new evidence cannot continue");
        assert!(matches!(
            error,
            LedgerError::InvalidContinuationDecision { ref reason, .. }
                if reason.contains("CONTINUE")
        ));

        let mut with_evidence = attempt("a-3", 1, ContinuationDecision::Continue);
        with_evidence.strategy_fingerprint = repeated.strategy_fingerprint.clone();
        history
            .record(&with_evidence, None)
            .expect("new evidence permits CONTINUE");

        let mut different = attempt("a-4", 1, ContinuationDecision::Continue);
        different.evidence_after = different.evidence_before.clone();
        different.strategy_fingerprint = "strategy:rewrite-module".to_owned();
        history
            .record(&different, None)
            .expect("a materially different strategy permits CONTINUE");

        let mut blank = attempt("a-5", 1, ContinuationDecision::Continue);
        blank.evidence_after = blank.evidence_before.clone();
        blank.strategy_description.clear();
        assert!(
            blank.validate(None).is_err(),
            "CONTINUE without new evidence or a stated strategy is refused"
        );
    }

    #[test]
    fn backtrack_requires_a_checkpoint_attribution() {
        let mut record = attempt("a", 4, ContinuationDecision::Backtrack);
        record.checkpoint_id = None;
        assert!(record.validate(None).is_err());
        record.checkpoint_id = Some(String::new());
        assert!(record.validate(None).is_err());
        record.checkpoint_id = Some("cp-1".to_owned());
        assert!(record.validate(None).is_ok());

        let mut wrong_level = attempt("b", 5, ContinuationDecision::Backtrack);
        wrong_level.checkpoint_id = Some("cp-1".to_owned());
        assert!(wrong_level.validate(None).is_err());
    }

    #[test]
    fn strategy_history_is_durable_and_detects_repeats() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let history = StrategyHistory::new(&ledger);
        history
            .record(&attempt("a-1", 1, ContinuationDecision::Continue), None)
            .expect("record");

        assert!(
            history
                .is_duplicate_strategy("t", "strategy:add-import")
                .expect("duplicate")
        );
        assert!(
            !history
                .is_duplicate_strategy("t", "strategy:rewrite-module")
                .expect("duplicate")
        );
        assert!(
            history
                .is_materially_different("t", "strategy:rewrite-module")
                .expect("different")
        );

        // Re-recording the same attempt is idempotent; a different body under
        // the same identity is a conflict.
        history
            .record(&attempt("a-1", 1, ContinuationDecision::Continue), None)
            .expect("idempotent");
        let mut changed = attempt("a-1", 1, ContinuationDecision::Continue);
        changed.outcome = RecoveryOutcome::Success;
        assert!(history.record(&changed, None).is_err());

        assert_eq!(history.attempts_for_task("t").expect("attempts").len(), 1);
    }

    #[test]
    fn exhaustion_transforms_the_strategy_and_never_terminates_the_goal() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let history = StrategyHistory::new(&ledger);
        history
            .record(&attempt("a-1", 9, ContinuationDecision::Continue), None)
            .expect("first");
        history
            .record(&attempt("a-2", 9, ContinuationDecision::Continue), None)
            .expect("second");

        let decision = history
            .recommend_continuation("t", true)
            .expect("recommend");
        assert_eq!(decision, ContinuationDecision::Backtrack);
        assert_ne!(decision, ContinuationDecision::Terminate);

        let decision = history
            .recommend_continuation("t", false)
            .expect("recommend");
        assert_eq!(decision, ContinuationDecision::Escalate);
        assert_ne!(decision, ContinuationDecision::Terminate);
    }

    #[test]
    fn materially_different_strategy_is_selected_before_resuming() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let history = StrategyHistory::new(&ledger);
        history
            .record(&attempt("a-1", 6, ContinuationDecision::Delegate), None)
            .expect("first");
        assert_eq!(
            history.recommend_continuation("t", false).expect("next"),
            ContinuationDecision::Delegate
        );
        let next = history
            .recommend_continuation("t", true)
            .expect("next with checkpoint");
        assert!(matches!(
            next,
            ContinuationDecision::Continue
                | ContinuationDecision::Delegate
                | ContinuationDecision::Backtrack
                | ContinuationDecision::Branch
                | ContinuationDecision::Escalate
        ));
    }
}
