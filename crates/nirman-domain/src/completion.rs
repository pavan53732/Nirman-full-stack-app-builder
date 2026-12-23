//! Completion vocabulary for M21 (build spec §5.7.2 and §27.10).
//!
//! `CompletionState` is the value set of `CompletionDecision`, written only by
//! the sole completion evaluator. `CompletionClassification` is the
//! user-facing §27.10 report vocabulary; it is not a task or session state and
//! is never presented as a pause or as completion.

token_enum! {
    /// `CompletionState` (build spec §5.7.2), the value set of
    /// `CompletionDecision`.
    pub enum CompletionState {
        /// The evaluator has not run for the current revision.
        NotEvaluated => "NOT_EVALUATED",
        /// The goal contract is not satisfied.
        NotComplete => "NOT_COMPLETE",
        /// Every completion condition holds.
        Completed => "COMPLETED",
        /// An unresolved blocking contradiction.
        Blocked => "BLOCKED",
        /// A decision the user must make.
        UserRequired => "USER_REQUIRED",
        /// A dependency change retired a prior `COMPLETED`.
        Invalidated => "INVALIDATED",
    }
}

token_enum! {
    /// The completion classifications of build spec §27.10, using their
    /// document spellings.
    pub enum CompletionClassification {
        /// All required conditions passed.
        Completed => "Completed",
        /// Required conditions passed with non-blocking issues.
        CompletedWithWarnings => "Completed with warnings",
        /// A dependency, environment, permission, or decision is missing.
        Blocked => "Blocked",
        /// Automated strategies were exhausted and user input is required.
        Escalated => "Escalated",
        /// The user or policy stopped the task.
        Cancelled => "Cancelled",
        /// The task ended without satisfying the goal and without a
        /// recoverable next step.
        Failed => "Failed",
        /// Independent work is exhausted while a requirement is `BLOCKED` or
        /// `USER_REQUIRED`.
        PartiallyBlocked => "PARTIALLY_BLOCKED",
    }
}

impl CompletionState {
    /// Only `COMPLETED` permits the session's completed mirror.
    pub fn permits_session_completion(self) -> bool {
        self == Self::Completed
    }

    /// The evaluator must run again for `NOT_EVALUATED` and `INVALIDATED`.
    pub fn needs_evaluation(self) -> bool {
        matches!(self, Self::NotEvaluated | Self::Invalidated)
    }
}

impl CompletionClassification {
    /// `PARTIALLY_BLOCKED` is neither completion nor a pause (ADR-226).
    pub fn is_partially_blocked(self) -> bool {
        self == Self::PartiallyBlocked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_state_tokens_are_exact() {
        assert_eq!(CompletionState::ALL.len(), 6);
        assert_eq!(CompletionState::NotComplete.as_str(), "NOT_COMPLETE");
        assert_eq!(
            CompletionState::parse("USER_REQUIRED"),
            Some(CompletionState::UserRequired)
        );
    }

    #[test]
    fn only_completed_permits_the_session_mirror() {
        for state in CompletionState::ALL {
            assert_eq!(
                state.permits_session_completion(),
                *state == CompletionState::Completed
            );
        }
        assert!(CompletionState::Invalidated.needs_evaluation());
    }

    #[test]
    fn classification_labels_match_the_document() {
        assert_eq!(
            CompletionClassification::CompletedWithWarnings.as_str(),
            "Completed with warnings"
        );
        assert_eq!(
            CompletionClassification::PartiallyBlocked.as_str(),
            "PARTIALLY_BLOCKED"
        );
        assert!(CompletionClassification::PartiallyBlocked.is_partially_blocked());
    }
}
