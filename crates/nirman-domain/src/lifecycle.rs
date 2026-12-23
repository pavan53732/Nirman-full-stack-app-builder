//! The two canonical lifecycle state sets.
//!
//! `TaskExecutionState` is the closed set of build spec §26.14, implemented
//! with exactly its names by technical architecture §5.1. `ProductLifecycleState`
//! is the session enum of build spec §5.7.2. No other lifecycle vocabulary is
//! defined here (AGENTS.md §15).

use serde::{Deserialize, Serialize};
use std::fmt;

/// The canonical task-execution state set (build spec §26.14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskExecutionState {
    /// Accepted, not yet planned.
    Queued,
    /// A plan is being produced.
    Planning,
    /// A plan exists and the task can run.
    Ready,
    /// The agent loop is executing.
    Running,
    /// Waiting for a user approval decision.
    WaitingApproval,
    /// Waiting for a physical resource.
    WaitingResource,
    /// Recovering from a classified failure.
    Recovering,
    /// Paused by a user or policy directive.
    Paused,
    /// Failed with a retryable classification.
    FailedRetryable,
    /// Cancellation requested; no further autonomous transition.
    CancelRequested,
    /// Validation is running.
    Validating,
    /// Unknown external effects are being resolved.
    Reconciling,
    /// Finished successfully.
    Completed,
    /// Needs a new user action or an explicit retry strategy.
    Escalated,
}

impl TaskExecutionState {
    /// Every member of the closed set, in declaration order.
    pub const ALL: [Self; 14] = [
        Self::Queued,
        Self::Planning,
        Self::Ready,
        Self::Running,
        Self::WaitingApproval,
        Self::WaitingResource,
        Self::Recovering,
        Self::Paused,
        Self::FailedRetryable,
        Self::CancelRequested,
        Self::Validating,
        Self::Reconciling,
        Self::Completed,
        Self::Escalated,
    ];

    /// The canonical token, identical to the build spec spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "QUEUED",
            Self::Planning => "PLANNING",
            Self::Ready => "READY",
            Self::Running => "RUNNING",
            Self::WaitingApproval => "WAITING_APPROVAL",
            Self::WaitingResource => "WAITING_RESOURCE",
            Self::Recovering => "RECOVERING",
            Self::Paused => "PAUSED",
            Self::FailedRetryable => "FAILED_RETRYABLE",
            Self::CancelRequested => "CANCEL_REQUESTED",
            Self::Validating => "VALIDATING",
            Self::Reconciling => "RECONCILING",
            Self::Completed => "COMPLETED",
            Self::Escalated => "ESCALATED",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == token)
    }

    /// A terminal state accepts no further transition.
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Escalated | Self::CancelRequested
        )
    }

    /// A task may continue automatically only from these states (§26.14).
    pub fn is_recoverable(self) -> bool {
        matches!(self, Self::FailedRetryable | Self::Recovering)
    }

    /// The transition edges of technical architecture §5.1.
    ///
    /// Every non-terminal state admits a cancel request (D4; BS §26.14): the
    /// edge into `CancelRequested` exists from each of them, and the three
    /// terminal states accept no transition at all.
    pub fn can_transition_to(self, next: Self) -> bool {
        use TaskExecutionState::*;
        match self {
            Queued => matches!(next, Planning | CancelRequested),
            Planning => matches!(next, Ready | CancelRequested),
            Ready => matches!(next, Running | CancelRequested),
            Running => matches!(
                next,
                WaitingApproval
                    | WaitingResource
                    | Recovering
                    | Paused
                    | FailedRetryable
                    | CancelRequested
                    | Validating
            ),
            WaitingApproval | WaitingResource | Recovering | Paused => {
                matches!(next, Running | CancelRequested)
            }
            FailedRetryable => matches!(next, Recovering | CancelRequested),
            Validating => matches!(next, Reconciling | CancelRequested),
            Reconciling => matches!(next, Completed | Escalated | CancelRequested),
            CancelRequested | Completed | Escalated => false,
        }
    }
}

impl fmt::Display for TaskExecutionState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The session product lifecycle enum of build spec §5.7.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProductLifecycleState {
    /// Session created.
    Created,
    /// Understanding, planning, or environment preparation.
    Planning,
    /// Android project synthesis.
    Synthesizing,
    /// Implementation work.
    Implementing,
    /// Preview work.
    Previewing,
    /// Testing or revalidation.
    Validating,
    /// Recovery.
    Recovering,
    /// Packaging.
    Packaging,
    /// Completed.
    Completed,
    /// Blocked by policy or an unrecoverable environment.
    Blocked,
    /// A user decision is required.
    UserRequired,
    /// Cancelled.
    Cancelled,
    /// Failed safely.
    SafelyFailed,
}

impl ProductLifecycleState {
    /// Every member of the closed set.
    pub const ALL: [Self; 13] = [
        Self::Created,
        Self::Planning,
        Self::Synthesizing,
        Self::Implementing,
        Self::Previewing,
        Self::Validating,
        Self::Recovering,
        Self::Packaging,
        Self::Completed,
        Self::Blocked,
        Self::UserRequired,
        Self::Cancelled,
        Self::SafelyFailed,
    ];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "CREATED",
            Self::Planning => "PLANNING",
            Self::Synthesizing => "SYNTHESIZING",
            Self::Implementing => "IMPLEMENTING",
            Self::Previewing => "PREVIEWING",
            Self::Validating => "VALIDATING",
            Self::Recovering => "RECOVERING",
            Self::Packaging => "PACKAGING",
            Self::Completed => "COMPLETED",
            Self::Blocked => "BLOCKED",
            Self::UserRequired => "USER_REQUIRED",
            Self::Cancelled => "CANCELLED",
            Self::SafelyFailed => "SAFELY_FAILED",
        }
    }

    /// A terminal session state.
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed
                | Self::Blocked
                | Self::UserRequired
                | Self::Cancelled
                | Self::SafelyFailed
        )
    }

    /// The forward edges of build spec §33.2, plus its safe terminal states.
    ///
    /// §33.2 specifies the forward chain
    /// `Created → Understanding → Planning → EnvironmentPreparing →
    /// ProjectSynthesizing → Implementing → Previewing → Testing → Recovering →
    /// Revalidating → Packaging → Completed` and names the safe terminal states
    /// `BlockedByPolicy`, `BlockedByMissingInformation`, `ProviderUnavailable`,
    /// `EnvironmentUnrecoverable`, `Cancelled`, and `SafelyFailed`. Mapped onto
    /// this enum that chain is `CREATED → PLANNING → SYNTHESIZING →
    /// IMPLEMENTING → PREVIEWING → VALIDATING → RECOVERING → VALIDATING →
    /// PACKAGING → COMPLETED`, so `VALIDATING` has two forward successors
    /// (`RECOVERING` for `Testing`, `PACKAGING` for `Revalidating`) and
    /// `RECOVERING` returns to `VALIDATING` for `Revalidating`.
    ///
    /// No back-edge is drawn: `PREVIEWING → IMPLEMENTING`, `VALIDATING →
    /// IMPLEMENTING`, and `RECOVERING → IMPLEMENTING` are rejected. Every safe
    /// terminal state is reachable from every non-terminal state.
    pub fn can_transition_to(self, next: Self) -> bool {
        use ProductLifecycleState::*;
        if self.is_terminal() {
            return false;
        }
        if matches!(next, Blocked | UserRequired | Cancelled | SafelyFailed) {
            return true;
        }
        match self {
            Created => next == Planning,
            Planning => next == Synthesizing,
            Synthesizing => next == Implementing,
            Implementing => next == Previewing,
            Previewing => next == Validating,
            Validating => matches!(next, Recovering | Packaging),
            Recovering => next == Validating,
            Packaging => next == Completed,
            Completed | Blocked | UserRequired | Cancelled | SafelyFailed => false,
        }
    }
}

impl fmt::Display for ProductLifecycleState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_state_set_is_closed_and_parses_both_ways() {
        for state in TaskExecutionState::ALL {
            assert_eq!(TaskExecutionState::parse(state.as_str()), Some(state));
        }
        assert_eq!(TaskExecutionState::parse("CANCELLED"), None);
    }

    #[test]
    fn cancel_requested_is_terminal() {
        assert!(TaskExecutionState::CancelRequested.is_terminal());
        assert!(
            !TaskExecutionState::CancelRequested.can_transition_to(TaskExecutionState::Completed)
        );
    }

    #[test]
    fn only_the_two_recoverable_states_continue_automatically() {
        let recoverable: Vec<_> = TaskExecutionState::ALL
            .into_iter()
            .filter(|s| s.is_recoverable())
            .map(|s| s.as_str())
            .collect();
        assert_eq!(recoverable, vec!["RECOVERING", "FAILED_RETRYABLE"]);
    }

    #[test]
    fn the_happy_path_is_walkable() {
        use TaskExecutionState::*;
        let path = [
            Queued,
            Planning,
            Ready,
            Running,
            Validating,
            Reconciling,
            Completed,
        ];
        for pair in path.windows(2) {
            assert!(
                pair[0].can_transition_to(pair[1]),
                "{:?} -> {:?}",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn an_invalid_edge_is_rejected() {
        use TaskExecutionState::*;
        assert!(!Queued.can_transition_to(Running));
        assert!(!Completed.can_transition_to(Running));
    }

    #[test]
    fn session_lifecycle_is_closed() {
        assert_eq!(ProductLifecycleState::ALL.len(), 13);
        assert!(ProductLifecycleState::Created.can_transition_to(ProductLifecycleState::Planning));
        assert!(
            !ProductLifecycleState::Completed.can_transition_to(ProductLifecycleState::Planning)
        );
    }

    #[test]
    fn session_lifecycle_walks_the_documented_forward_chain() {
        use ProductLifecycleState::*;
        // BS §33.2: Created → … → Implementing → Previewing → Testing →
        // Recovering → Revalidating → Packaging → Completed.
        let path = [
            Created,
            Planning,
            Synthesizing,
            Implementing,
            Previewing,
            Validating,
            Recovering,
            Validating,
            Packaging,
            Completed,
        ];
        for pair in path.windows(2) {
            assert!(
                pair[0].can_transition_to(pair[1]),
                "{:?} -> {:?} is drawn by BS §33.2",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn session_lifecycle_rejects_undocumented_back_edges() {
        use ProductLifecycleState::*;
        // BS §33.2 draws only the forward chain, so these are rejected.
        assert!(!Previewing.can_transition_to(Implementing));
        assert!(!Validating.can_transition_to(Implementing));
        assert!(!Recovering.can_transition_to(Implementing));
    }

    #[test]
    fn session_lifecycle_rejects_undocumented_skips() {
        use ProductLifecycleState::*;
        assert!(!Implementing.can_transition_to(Validating));
        assert!(!Implementing.can_transition_to(Recovering));
        assert!(!Implementing.can_transition_to(Packaging));
        assert!(!Validating.can_transition_to(Completed));
    }

    #[test]
    fn every_non_terminal_session_state_reaches_every_safe_terminal() {
        use ProductLifecycleState::*;
        // BS §33.2 names the safe terminal states without restricting entry.
        let safe_terminals = [Blocked, UserRequired, Cancelled, SafelyFailed];
        for state in ProductLifecycleState::ALL {
            if state.is_terminal() {
                continue;
            }
            for terminal in safe_terminals {
                assert!(
                    state.can_transition_to(terminal),
                    "{:?} must reach safe terminal {:?}",
                    state,
                    terminal
                );
            }
        }
    }

    #[test]
    fn task_cancellation_is_drawn_from_every_non_terminal_state() {
        use TaskExecutionState::*;
        // D4: a user or policy cancel request is admitted from every state that
        // is not already terminal, and from none that is (BS §26.14, TA §5.1).
        for state in [
            Queued,
            Planning,
            Ready,
            Running,
            WaitingApproval,
            WaitingResource,
            Recovering,
            Paused,
            FailedRetryable,
            Validating,
            Reconciling,
        ] {
            assert!(
                state.can_transition_to(CancelRequested),
                "{:?} -> CANCEL_REQUESTED is admitted",
                state
            );
        }
        for terminal in [CancelRequested, Completed, Escalated] {
            assert!(
                !terminal.can_transition_to(CancelRequested),
                "{:?} is terminal and accepts no cancel transition",
                terminal
            );
        }
    }
}
