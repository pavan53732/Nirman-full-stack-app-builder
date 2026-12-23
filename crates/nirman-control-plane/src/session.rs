//! `SessionReducer`: the `LifecycleAuthority` (TA §36.2, §45.1).
//!
//! `SessionReducer` is the only public path that commits a task-execution
//! (build spec §26.14, TA §5.1) or session-lifecycle (build spec §33.2)
//! transition. Everything else proposes: the kernel's `AgentLoopReducer`,
//! workers, skills, hooks, the UI, `RecoveryAuthority`, and `TaskScheduler`
//! hand it a typed [`TransitionProposal`] or [`SessionTransitionProposal`],
//! and it validates the edge, writes the durable state, and appends the event.
//! A proposal names its origin with the closed [`TransitionActor`] set, so no
//! free-form actor label can reach the ledger.

use crate::ledger::{Ledger, LedgerError, SessionRecord, TaskRecord};
use nirman_domain::lifecycle::{ProductLifecycleState, TaskExecutionState};

/// A canonical authority that may propose or commit a lifecycle transition.
///
/// The set is closed: it contains only names the canonical documents define,
/// and it is the only vocabulary the ledger accepts for a transition actor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransitionActor {
    /// `LifecycleAuthority`, implemented by [`SessionReducer`]: the only
    /// committer of task and session lifecycle state (TA §45.1, §57.12).
    LifecycleAuthority,
    /// `TaskScheduler`: proposes admission and execution-start transitions
    /// (TA §7.1, §57.12).
    TaskScheduler,
    /// `RecoveryAuthority`: proposes recovery and rehydration transitions
    /// (TA §21, §57.12).
    RecoveryAuthority,
    /// The kernel's deterministic `AgentLoopReducer`, which proposes the next
    /// task-execution state and commits nothing (TA §45.1, §58.2).
    AgentLoopReducer,
}

impl TransitionActor {
    /// Every member of the closed set.
    pub const ALL: [Self; 4] = [
        Self::LifecycleAuthority,
        Self::TaskScheduler,
        Self::RecoveryAuthority,
        Self::AgentLoopReducer,
    ];

    /// The canonical name, spelled exactly as the registry does.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LifecycleAuthority => "LifecycleAuthority",
            Self::TaskScheduler => "TaskScheduler",
            Self::RecoveryAuthority => "RecoveryAuthority",
            Self::AgentLoopReducer => "AgentLoopReducer",
        }
    }

    /// Parse a canonical name.
    ///
    /// Any other label is rejected with
    /// [`LedgerError::UnknownTransitionActor`]; nothing is defaulted.
    pub fn parse(token: &str) -> Result<Self, LedgerError> {
        Self::ALL
            .into_iter()
            .find(|actor| actor.as_str() == token)
            .ok_or_else(|| LedgerError::UnknownTransitionActor(token.to_owned()))
    }
}

/// The lease identity a proposal was issued under (TA §5.2, §27.4).
///
/// It is the fencing half of a proposal's premises: the epoch names the attempt
/// that reasoned about the task, and a reclaim mints a strictly higher epoch, so
/// a proposal from a superseded attempt cannot commit. A proposal that names no
/// lease makes no fencing claim; one that names a lease must name a live lease
/// of the same task at its current epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionFence {
    /// The lease the proposer acted under.
    pub lease_id: String,
    /// Its fencing epoch.
    pub lease_epoch: u64,
}

impl TransitionFence {
    /// Build a fence from a lease identity and its epoch.
    pub fn new(lease_id: impl Into<String>, lease_epoch: u64) -> Self {
        Self {
            lease_id: lease_id.into(),
            lease_epoch,
        }
    }
}

/// A proposed task-execution transition, awaiting the reducer's decision.
///
/// Besides the edge and its origin, a proposal carries the premises it was
/// reasoned from: the task revision it observed, the lease identity it acted
/// under, and the evidence reference a completion rests on. The reducer verifies
/// each premise it is given and refuses the proposal when it disagrees with the
/// ledger, rather than re-anchoring it onto newer state (TA §45.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionProposal {
    /// Task the transition applies to.
    pub task_id: String,
    /// Requested next state.
    pub next: TaskExecutionState,
    /// Why the transition is requested.
    pub reason: String,
    /// Canonical authority that proposed it.
    pub proposed_by: TransitionActor,
    /// The task revision the proposer observed, when it observed one.
    pub expected_revision: Option<u64>,
    /// The lease identity the proposer acted under, when it held one.
    pub fence: Option<TransitionFence>,
    /// The evidence reference the transition rests on, when it rests on one.
    ///
    /// A transition to `COMPLETED` requires one: completion without evidence is
    /// exactly the evidence-free promotion the reducer must reject.
    pub evidence_ref: Option<String>,
}

impl TransitionProposal {
    /// Build a proposal that names no revision, lease, or evidence premise.
    pub fn new(
        task_id: impl Into<String>,
        next: TaskExecutionState,
        reason: impl Into<String>,
        proposed_by: TransitionActor,
    ) -> Self {
        Self {
            task_id: task_id.into(),
            next,
            reason: reason.into(),
            proposed_by,
            expected_revision: None,
            fence: None,
            evidence_ref: None,
        }
    }

    /// Declare the task revision this proposal was reasoned from.
    #[must_use]
    pub fn with_expected_revision(mut self, revision: u64) -> Self {
        self.expected_revision = Some(revision);
        self
    }

    /// Declare the lease identity this proposal acts under.
    #[must_use]
    pub fn with_fence(mut self, fence: TransitionFence) -> Self {
        self.fence = Some(fence);
        self
    }

    /// Declare the evidence reference this transition rests on.
    #[must_use]
    pub fn with_evidence_ref(mut self, evidence_ref: impl Into<String>) -> Self {
        self.evidence_ref = Some(evidence_ref.into());
        self
    }
}

/// A proposed session-lifecycle transition, awaiting the reducer's decision.
///
/// A session has no worker lease, so its premises are the revision it observed
/// and any evidence reference it rests on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTransitionProposal {
    /// Session the transition applies to.
    pub session_id: String,
    /// Requested next state.
    pub next: ProductLifecycleState,
    /// Why the transition is requested.
    pub reason: String,
    /// Canonical authority that proposed it.
    pub proposed_by: TransitionActor,
    /// The session revision the proposer observed, when it observed one.
    pub expected_revision: Option<u64>,
    /// The evidence reference the transition rests on, when it rests on one.
    pub evidence_ref: Option<String>,
}

impl SessionTransitionProposal {
    /// Build a proposal that names no revision or evidence premise.
    pub fn new(
        session_id: impl Into<String>,
        next: ProductLifecycleState,
        reason: impl Into<String>,
        proposed_by: TransitionActor,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            next,
            reason: reason.into(),
            proposed_by,
            expected_revision: None,
            evidence_ref: None,
        }
    }

    /// Declare the session revision this proposal was reasoned from.
    #[must_use]
    pub fn with_expected_revision(mut self, revision: u64) -> Self {
        self.expected_revision = Some(revision);
        self
    }

    /// Declare the evidence reference this transition rests on.
    #[must_use]
    pub fn with_evidence_ref(mut self, evidence_ref: impl Into<String>) -> Self {
        self.evidence_ref = Some(evidence_ref.into());
        self
    }
}

/// A committed task transition, as read back from the ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskTransition {
    /// Durable row identity, in commit order.
    pub transition_id: u64,
    /// Task the transition applied to.
    pub task_id: String,
    /// Prior state; `None` for the initial admission into `QUEUED`.
    pub from: Option<TaskExecutionState>,
    /// State the transition entered.
    pub to: TaskExecutionState,
    /// Recorded reason.
    pub reason: String,
    /// Canonical authority that proposed it.
    pub actor: TransitionActor,
    /// Event sequence of the transition's event.
    pub event_sequence: u64,
    /// Commit time, epoch seconds.
    pub recorded_at: u64,
}

/// The `LifecycleAuthority` over the durable ledger.
pub struct SessionReducer<'a> {
    ledger: &'a Ledger,
}

impl<'a> SessionReducer<'a> {
    /// Create a reducer over `ledger`.
    pub fn new(ledger: &'a Ledger) -> Self {
        Self { ledger }
    }

    /// Admit a task in `QUEUED` under a proposing authority.
    pub fn admit_task(
        &self,
        project_id: &str,
        task_id: &str,
        reason: &str,
        proposed_by: TransitionActor,
    ) -> Result<TaskRecord, LedgerError> {
        self.ledger
            .admit_task(project_id, task_id, reason, proposed_by)
    }

    /// Commit a proposed task transition, or reject it.
    ///
    /// The edge is validated against TA §5.1 before anything is written; a
    /// rejected proposal changes no state.
    pub fn commit_task(&self, proposal: &TransitionProposal) -> Result<TaskRecord, LedgerError> {
        self.ledger.commit_task_transition(proposal)
    }

    /// Admit a session in `CREATED` under a proposing authority.
    pub fn admit_session(
        &self,
        project_id: &str,
        session_id: &str,
        reason: &str,
        proposed_by: TransitionActor,
    ) -> Result<SessionRecord, LedgerError> {
        self.ledger
            .admit_session(project_id, session_id, reason, proposed_by)
    }

    /// Commit a proposed session transition, or reject it.
    ///
    /// The edge is validated against build spec §33.2 before anything is
    /// written; a rejected proposal changes no state.
    pub fn commit_session(
        &self,
        proposal: &SessionTransitionProposal,
    ) -> Result<SessionRecord, LedgerError> {
        self.ledger.commit_session_transition(proposal)
    }

    /// Read one session.
    pub fn session(&self, session_id: &str) -> Result<Option<SessionRecord>, LedgerError> {
        self.ledger.session(session_id)
    }
}
