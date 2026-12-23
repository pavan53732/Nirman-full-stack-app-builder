//! The export copy states of build spec §78.2 and the exact permitted
//! transitions between them.
//!
//! The states are not one linear chain: `UNKNOWN` is entered only when a copy
//! may have partially completed, and it must be reconciled before anything is
//! retried.

use std::fmt;

use crate::error::ExportError;

/// The export states of build spec §78.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ExportState {
    /// Accepted, no copy started.
    Requested,
    /// A copy is in progress.
    Copying,
    /// The copy reported success.
    Copied,
    /// The outcome of the copy is unknown.
    Unknown,
    /// Inspecting the destination to resolve an unknown outcome.
    Reconciling,
    /// Copy and hash verified.
    Verified,
    /// The copy failed.
    Failed,
    /// Blocked by a policy or identity condition.
    Blocked,
}

impl ExportState {
    /// Every state, in canonical order.
    pub const ALL: [Self; 8] = [
        Self::Requested,
        Self::Copying,
        Self::Copied,
        Self::Unknown,
        Self::Reconciling,
        Self::Verified,
        Self::Failed,
        Self::Blocked,
    ];

    const FROM_REQUESTED: [Self; 2] = [Self::Copying, Self::Blocked];
    const FROM_COPYING: [Self; 3] = [Self::Copied, Self::Unknown, Self::Failed];
    const FROM_COPIED: [Self; 2] = [Self::Verified, Self::Failed];
    const FROM_UNKNOWN: [Self; 1] = [Self::Reconciling];
    const FROM_RECONCILING: [Self; 3] = [Self::Verified, Self::Failed, Self::Blocked];
    const NONE: [Self; 0] = [];

    /// The canonical uppercase token written into
    /// `ExportVerificationRecord.exportOperationState`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "REQUESTED",
            Self::Copying => "COPYING",
            Self::Copied => "COPIED",
            Self::Unknown => "UNKNOWN",
            Self::Reconciling => "RECONCILING",
            Self::Verified => "VERIFIED",
            Self::Failed => "FAILED",
            Self::Blocked => "BLOCKED",
        }
    }

    /// Parse a canonical token.
    #[must_use]
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|state| state.as_str() == token.trim())
    }

    /// Whether this state is terminal. A terminal record is never reopened;
    /// a new export supersedes it under a new fingerprint and key.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Verified | Self::Failed | Self::Blocked)
    }

    /// Whether this state is on the reconciliation path.
    ///
    /// `UNKNOWN` and `RECONCILING` are the states in which the record requires
    /// a `reconciliationReference` and a `failureEvidenceId` before any retry
    /// (TA §83.2).
    #[must_use]
    pub const fn is_reconciliation_path(self) -> bool {
        matches!(self, Self::Unknown | Self::Reconciling)
    }

    /// The transitions permitted from this state by build spec §78.2.
    #[must_use]
    pub const fn permitted_transitions(self) -> &'static [Self] {
        match self {
            Self::Requested => &Self::FROM_REQUESTED,
            Self::Copying => &Self::FROM_COPYING,
            Self::Copied => &Self::FROM_COPIED,
            Self::Unknown => &Self::FROM_UNKNOWN,
            Self::Reconciling => &Self::FROM_RECONCILING,
            Self::Verified | Self::Failed | Self::Blocked => &Self::NONE,
        }
    }

    /// Whether `next` is an exact permitted transition from this state.
    #[must_use]
    pub fn can_transition_to(self, next: Self) -> bool {
        self.permitted_transitions().contains(&next)
    }

    /// Apply `next`, or reject it as an illegal transition.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError::IllegalTransition`] when build spec §78.2 does
    /// not permit the edge.
    pub fn transition(self, next: Self) -> Result<Self, ExportError> {
        if self.can_transition_to(next) {
            Ok(next)
        } else {
            Err(ExportError::IllegalTransition {
                from: self,
                to: next,
            })
        }
    }
}

impl fmt::Display for ExportState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::ExportState;

    #[test]
    fn every_state_round_trips_through_its_token() {
        for state in ExportState::ALL {
            assert_eq!(ExportState::parse(state.as_str()), Some(state));
        }
        assert_eq!(ExportState::parse("verified"), None);
        assert_eq!(ExportState::parse(""), None);
    }

    #[test]
    fn terminal_states_have_no_outgoing_edges() {
        for state in [
            ExportState::Verified,
            ExportState::Failed,
            ExportState::Blocked,
        ] {
            assert!(state.is_terminal());
            assert!(state.permitted_transitions().is_empty());
        }
        for state in [
            ExportState::Requested,
            ExportState::Copying,
            ExportState::Copied,
            ExportState::Unknown,
            ExportState::Reconciling,
        ] {
            assert!(!state.is_terminal());
        }
    }

    #[test]
    fn only_unknown_and_reconciling_are_on_the_reconciliation_path() {
        for state in ExportState::ALL {
            assert_eq!(
                state.is_reconciliation_path(),
                matches!(state, ExportState::Unknown | ExportState::Reconciling),
                "{state}"
            );
        }
    }

    #[test]
    fn the_bs_78_2_table_is_exact() {
        let permitted = [
            (ExportState::Requested, ExportState::Copying),
            (ExportState::Requested, ExportState::Blocked),
            (ExportState::Copying, ExportState::Copied),
            (ExportState::Copying, ExportState::Unknown),
            (ExportState::Copying, ExportState::Failed),
            (ExportState::Copied, ExportState::Verified),
            (ExportState::Copied, ExportState::Failed),
            (ExportState::Unknown, ExportState::Reconciling),
            (ExportState::Reconciling, ExportState::Verified),
            (ExportState::Reconciling, ExportState::Failed),
            (ExportState::Reconciling, ExportState::Blocked),
        ];
        for from in ExportState::ALL {
            for to in ExportState::ALL {
                assert_eq!(
                    from.can_transition_to(to),
                    permitted.contains(&(from, to)),
                    "{from} -> {to}"
                );
            }
        }
    }

    #[test]
    fn illegal_edges_are_typed_errors() {
        let error = ExportState::Verified
            .transition(ExportState::Copying)
            .expect_err("terminal state must not reopen");
        assert_eq!(
            error,
            crate::error::ExportError::IllegalTransition {
                from: ExportState::Verified,
                to: ExportState::Copying,
            }
        );
        assert_eq!(
            ExportState::Requested.transition(ExportState::Verified),
            Err(crate::error::ExportError::IllegalTransition {
                from: ExportState::Requested,
                to: ExportState::Verified,
            })
        );
    }
}
