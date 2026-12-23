//! `TaskScheduler` — idempotent task admission and lifecycle commands.
//!
//! Every state change goes through the `SessionReducer`, which validates the
//! transition against technical architecture §5.1. The scheduler holds no
//! state of its own; the ledger is the authority.
//!
//! Admission and execution are separate steps. [`TaskScheduler::admit`] leaves
//! a task `QUEUED`, where it is visible to [`TaskScheduler::ready_tasks`] and
//! claimable by a worker; [`TaskScheduler::begin_execution`] walks a claimed
//! task through the legal pre-running edges to `RUNNING`.
//! [`TaskScheduler::start`] is the combined path for a UI-initiated task that
//! runs immediately without a worker claim.

use crate::coordination::{DependencyEdge, TaskClaim};
use crate::ledger::{Ledger, LedgerError, TaskRecord};
use crate::session::{SessionReducer, TransitionActor, TransitionProposal};
use nirman_domain::lifecycle::TaskExecutionState;

/// The scheduler over the durable ledger.
pub struct TaskScheduler<'a> {
    ledger: &'a Ledger,
}

impl<'a> TaskScheduler<'a> {
    /// Create a scheduler over `ledger`.
    pub fn new(ledger: &'a Ledger) -> Self {
        Self { ledger }
    }

    /// Admit a task into `QUEUED` without starting it.
    ///
    /// The task is then part of the ready set and can be claimed by a worker.
    pub fn admit(
        &self,
        project_id: &str,
        task_id: &str,
        goal: &str,
    ) -> Result<TaskRecord, LedgerError> {
        SessionReducer::new(self.ledger).admit_task(
            project_id,
            task_id,
            goal,
            TransitionActor::TaskScheduler,
        )
    }

    /// Admit a task and walk it to `RUNNING` through the legal edges.
    ///
    /// `QUEUED → PLANNING → READY → RUNNING` is the admission path of technical
    /// architecture §5.1. Each step is a durable transition committed by the
    /// `SessionReducer`. The task carries no worker claim, so it is not in the
    /// ready set afterwards; schedulable work uses [`TaskScheduler::admit`],
    /// [`TaskScheduler::claim`], and [`TaskScheduler::begin_execution`] instead.
    pub fn start(
        &self,
        project_id: &str,
        task_id: &str,
        goal: &str,
    ) -> Result<TaskRecord, LedgerError> {
        let task = self.admit(project_id, task_id, goal)?;
        self.walk_to_running(&task.task_id)
    }

    /// Start execution of a task already claimed by `worker_id`.
    ///
    /// The claim is the fencing check: a worker that holds no claim on the task
    /// cannot start it. The task then walks `QUEUED → PLANNING → READY →
    /// RUNNING`; the claim stays held until the worker releases it. A retry
    /// after a partial walk resumes from the task's durable state, and a task
    /// already `RUNNING` under this claim is returned unchanged.
    pub fn begin_execution(
        &self,
        task_id: &str,
        worker_id: &str,
    ) -> Result<TaskRecord, LedgerError> {
        let claim = self.ledger.task_claim(task_id)?;
        if !matches!(&claim, Some(claim) if claim.worker_id == worker_id) {
            return Err(LedgerError::ClaimNotHeld {
                task_id: task_id.to_owned(),
                worker_id: worker_id.to_owned(),
            });
        }
        self.walk_to_running(task_id)
    }

    fn walk_to_running(&self, task_id: &str) -> Result<TaskRecord, LedgerError> {
        let reducer = SessionReducer::new(self.ledger);
        let mut task = self
            .ledger
            .task(task_id)?
            .ok_or_else(|| LedgerError::TaskNotFound(task_id.to_owned()))?;
        // Each admission step is its own committed transaction, so a process
        // that stops between two steps leaves the task on the admission path.
        // The walk is therefore the suffix still outstanding from the durable
        // state, not a fixed replay from `QUEUED`: replaying a committed edge
        // would reject the retry forever. A task already `RUNNING` has an
        // empty suffix and is returned unchanged (idempotent retry).
        let remaining: &[(&str, TaskExecutionState)] = match task.state {
            TaskExecutionState::Queued => &[
                ("admission: plan requested", TaskExecutionState::Planning),
                ("admission: plan accepted", TaskExecutionState::Ready),
                ("admission: execution started", TaskExecutionState::Running),
            ],
            TaskExecutionState::Planning => &[
                ("admission: plan accepted", TaskExecutionState::Ready),
                ("admission: execution started", TaskExecutionState::Running),
            ],
            TaskExecutionState::Ready => {
                &[("admission: execution started", TaskExecutionState::Running)]
            }
            TaskExecutionState::Running => &[],
            other => {
                return Err(LedgerError::InvalidTransition {
                    from: other,
                    to: TaskExecutionState::Running,
                });
            }
        };
        for &(reason, next) in remaining {
            task = reducer.commit_task(&TransitionProposal::new(
                task.task_id.clone(),
                next,
                reason,
                TransitionActor::TaskScheduler,
            ))?;
        }
        Ok(task)
    }

    fn commit(
        &self,
        task_id: &str,
        next: TaskExecutionState,
        reason: &str,
    ) -> Result<TaskRecord, LedgerError> {
        SessionReducer::new(self.ledger).commit_task(&TransitionProposal::new(
            task_id,
            next,
            reason,
            TransitionActor::LifecycleAuthority,
        ))
    }

    /// Pause a running task.
    pub fn pause(&self, task_id: &str) -> Result<TaskRecord, LedgerError> {
        self.commit(task_id, TaskExecutionState::Paused, "user directive: pause")
    }

    /// Resume a paused task.
    pub fn resume(&self, task_id: &str) -> Result<TaskRecord, LedgerError> {
        self.commit(
            task_id,
            TaskExecutionState::Running,
            "user directive: resume",
        )
    }

    /// Request cancellation. `CANCEL_REQUESTED` is terminal (§26.14), and it is
    /// reachable from every non-terminal state (D4).
    ///
    /// A cancelled task owns no queued work, so a claim held on it is released
    /// after the transition commits: the task never reappears in the ready set
    /// under a worker that is no longer allowed to run it (TA §7.1).
    pub fn cancel(&self, task_id: &str) -> Result<TaskRecord, LedgerError> {
        let task = self.commit(
            task_id,
            TaskExecutionState::CancelRequested,
            "user directive: cancel",
        )?;
        if let Some(claim) = self.ledger.task_claim(task_id)? {
            self.ledger.release_task_claim(task_id, &claim.worker_id)?;
        }
        Ok(task)
    }

    /// Record a dependency edge (M8 dependency-aware scheduling).
    pub fn add_dependency(
        &self,
        project_id: &str,
        task_id: &str,
        depends_on_task_id: &str,
    ) -> Result<DependencyEdge, LedgerError> {
        self.ledger
            .add_task_dependency(project_id, task_id, depends_on_task_id)
    }

    /// The ready set of a project: unclaimed queued tasks with complete
    /// dependencies.
    pub fn ready_tasks(&self, project_id: &str) -> Result<Vec<String>, LedgerError> {
        self.ledger.ready_tasks(project_id)
    }

    /// Atomically claim a queued task for one worker.
    pub fn claim(&self, task_id: &str, worker_id: &str) -> Result<Option<TaskClaim>, LedgerError> {
        self.ledger.claim_task(task_id, worker_id)
    }

    /// Release a claim held by one worker.
    pub fn release(&self, task_id: &str, worker_id: &str) -> Result<bool, LedgerError> {
        self.ledger.release_task_claim(task_id, worker_id)
    }

    /// Reclaim claims older than `stale_before` (epoch seconds).
    pub fn reclaim_stale(&self, stale_before: u64) -> Result<Vec<TaskClaim>, LedgerError> {
        self.ledger.reclaim_stale_claims(stale_before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claimed_task(ledger: &Ledger) -> TaskScheduler<'_> {
        let scheduler = TaskScheduler::new(ledger);
        scheduler.admit("p", "t", "goal").expect("admit");
        assert!(scheduler.claim("t", "worker-a").expect("claim").is_some());
        scheduler
    }

    #[test]
    fn a_retry_resumes_a_half_walked_admission_path() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let scheduler = claimed_task(&ledger);
        // Simulate a process that stopped after the first admission step: the
        // task is durably `PLANNING` and the claim is still held.
        SessionReducer::new(&ledger)
            .commit_task(&TransitionProposal::new(
                "t",
                TaskExecutionState::Planning,
                "admission: plan requested",
                TransitionActor::TaskScheduler,
            ))
            .expect("partial walk");

        let task = scheduler
            .begin_execution("t", "worker-a")
            .expect("the retry resumes from the durable state");
        assert_eq!(task.state, TaskExecutionState::Running);
    }

    #[test]
    fn beginning_execution_twice_is_idempotent() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let scheduler = claimed_task(&ledger);
        let first = scheduler
            .begin_execution("t", "worker-a")
            .expect("first begin");
        assert_eq!(first.state, TaskExecutionState::Running);

        let second = scheduler
            .begin_execution("t", "worker-a")
            .expect("a retry is accepted");
        assert_eq!(second.state, TaskExecutionState::Running);
        assert_eq!(
            second.revision, first.revision,
            "the retry commits no second transition"
        );
    }

    #[test]
    fn a_claimed_task_in_an_unrelated_state_cannot_be_started() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let scheduler = claimed_task(&ledger);
        let reducer = SessionReducer::new(&ledger);
        for next in [
            TaskExecutionState::Planning,
            TaskExecutionState::Ready,
            TaskExecutionState::Running,
            TaskExecutionState::Paused,
        ] {
            reducer
                .commit_task(&TransitionProposal::new(
                    "t",
                    next,
                    "test: drive to a state off the admission path",
                    TransitionActor::LifecycleAuthority,
                ))
                .expect("legal transition");
        }

        let error = scheduler
            .begin_execution("t", "worker-a")
            .expect_err("only the admission path can be walked");
        assert!(
            matches!(
                error,
                LedgerError::InvalidTransition {
                    from: TaskExecutionState::Paused,
                    to: TaskExecutionState::Running
                }
            ),
            "{error:?}"
        );
    }
}
