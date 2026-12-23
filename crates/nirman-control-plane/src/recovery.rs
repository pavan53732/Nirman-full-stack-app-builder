//! `RecoveryAuthority`: recovery proposals (TA §21, §57.12).
//!
//! Recovery never writes lifecycle state. After a supervisor restart it reads
//! the durable task rows and proposes, per task, either a transition back into
//! `RECOVERING` or that the task be left to its owner. The [`crate::SessionReducer`]
//! is the only authority that commits those proposals.

use crate::ledger::{Ledger, LedgerError, TaskRecord};
use crate::session::{TransitionActor, TransitionProposal};
use nirman_domain::lifecycle::TaskExecutionState;

/// What recovery proposes for one non-terminal task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryProposal {
    /// The task was interrupted mid-execution and should rehydrate.
    Transition(TransitionProposal),
    /// The task cannot continue automatically; leave it as it is.
    Leave(TaskRecord),
}

/// The recovery authority over the durable ledger.
pub struct RecoveryAuthority<'a> {
    ledger: &'a Ledger,
}

impl<'a> RecoveryAuthority<'a> {
    /// Create a recovery authority over `ledger`.
    pub fn new(ledger: &'a Ledger) -> Self {
        Self { ledger }
    }

    /// Propose a step for every non-terminal task, in durable order.
    ///
    /// A task that can legally move to `RECOVERING` gets a transition
    /// proposal; every other non-terminal task is proposed to be left alone so
    /// the caller can decide its next step. Nothing is committed here.
    pub fn propose_interrupted(&self) -> Result<Vec<RecoveryProposal>, LedgerError> {
        let tasks = self.ledger.non_terminal_tasks()?;
        Ok(tasks
            .into_iter()
            .map(|task| {
                if task.state.can_transition_to(TaskExecutionState::Recovering) {
                    RecoveryProposal::Transition(TransitionProposal::new(
                        task.task_id.clone(),
                        TaskExecutionState::Recovering,
                        "supervisor restart: interrupted task rehydrated from the ledger",
                        TransitionActor::RecoveryAuthority,
                    ))
                } else {
                    RecoveryProposal::Leave(task)
                }
            })
            .collect())
    }
}
