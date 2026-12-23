//! `SkillInvocationRecord` (technical architecture §19.1; `nirman-schemas.md`
//! §2.16).
//!
//! An invocation is written after an `ADMITTED` admission and before the
//! instruction body runs, so it pins the admitted version for the session
//! (ADR-154). It links the tool calls and evidence items the invocation
//! produced, and it is invalidated when the environment fingerprint, skill
//! version, or project revision it was bound to changes.

use std::fmt;

use nirman_policy::PolicyOutcome;
use serde::{Deserialize, Serialize};

use crate::admission::{AdmissionDecision, SkillAdmission};

/// One tool call made under an invocation, with the policy outcome the
/// mediation produced.
///
/// Tool calls are ordinary policy-engine calls (TA §19.1); the invocation only
/// links them. The outcome is stored as the stable `ALLOW`/`ASK`/`DENY` token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillToolCall {
    /// Identity of the mediated tool call.
    pub tool_call_id: String,
    /// The policy outcome token for that call.
    pub policy_outcome: String,
}

impl SkillToolCall {
    /// Builds one linked tool call from a policy outcome.
    #[must_use]
    pub fn new(tool_call_id: impl Into<String>, outcome: PolicyOutcome) -> Self {
        Self {
            tool_call_id: tool_call_id.into(),
            policy_outcome: outcome.as_str().to_owned(),
        }
    }
}

/// `SkillInvocationRecord.outcome`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InvocationOutcome {
    /// The invocation produced its declared output.
    Completed,
    /// The invocation ran but failed.
    Failed,
    /// The invocation was cancelled.
    Cancelled,
    /// The invocation could not proceed.
    Blocked,
}

impl InvocationOutcome {
    /// The wire token of the schema.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "COMPLETED",
            Self::Failed => "FAILED",
            Self::Cancelled => "CANCELLED",
            Self::Blocked => "BLOCKED",
        }
    }
}

/// Why an invocation could not be started or advanced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillInvocationError {
    /// The admission did not admit the skill.
    NotAdmitted {
        /// The skill that was refused.
        skill_id: String,
        /// The admission decision.
        decision: AdmissionDecision,
    },
    /// The invocation already carries an outcome.
    AlreadyCompleted {
        /// The invocation identity.
        invocation_id: String,
    },
}

impl fmt::Display for SkillInvocationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAdmitted { skill_id, decision } => write!(
                f,
                "skill `{skill_id}` was not admitted (decision {})",
                decision.as_str()
            ),
            Self::AlreadyCompleted { invocation_id } => {
                write!(f, "invocation `{invocation_id}` already has an outcome")
            }
        }
    }
}

impl std::error::Error for SkillInvocationError {}

/// One runtime use of an admitted skill, with exactly the fields of
/// `SkillInvocationRecord` (`nirman-schemas.md` §2.16).
///
/// `outcome` and `completedAt` are `None` while the invocation is in flight;
/// they are filled by [`Self::complete`]. The record is written before
/// execution so version pinning survives a restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInvocationRecord {
    /// Unique invocation identity.
    pub invocation_id: String,
    /// The admission that admitted this invocation.
    pub admission_id: String,
    /// Skill identity, pinned.
    pub skill_id: String,
    /// Skill version, pinned from the admission (ADR-154).
    pub skill_version: String,
    /// Session scope.
    pub session_id: String,
    /// Task scope.
    pub task_id: String,
    /// Worker that executes the instructions.
    pub worker_id: String,
    /// Project revision the invocation is bound to.
    pub project_revision: String,
    /// Environment fingerprint the invocation is bound to.
    pub environment_fingerprint: String,
    /// Reference to the bound input, when the skill declares an input schema.
    pub input_ref: Option<String>,
    /// Reference to the produced output, when one exists.
    pub output_ref: Option<String>,
    /// Tool calls made under this invocation, each with its policy outcome.
    pub tool_call_ids: Vec<SkillToolCall>,
    /// Evidence items this invocation produced or consumed.
    pub evidence_ids: Vec<String>,
    /// Final outcome; `None` while in flight.
    pub outcome: Option<InvocationOutcome>,
    /// Set when a bound identity changed and the record can no longer support
    /// completion.
    pub invalidated_by: Option<String>,
    /// When the invocation started.
    pub started_at: String,
    /// When the invocation reached an outcome.
    pub completed_at: Option<String>,
}

impl SkillInvocationRecord {
    /// Starts an invocation from an admitted skill.
    ///
    /// # Errors
    ///
    /// Returns [`SkillInvocationError::NotAdmitted`] when the admission is
    /// not `ADMITTED`; the version is then never pinned.
    pub fn begin(
        invocation_id: impl Into<String>,
        admission: &SkillAdmission,
        worker_id: impl Into<String>,
        project_revision: impl Into<String>,
        input_ref: Option<String>,
        started_at: impl Into<String>,
    ) -> Result<Self, SkillInvocationError> {
        if !admission.is_admitted() {
            return Err(SkillInvocationError::NotAdmitted {
                skill_id: admission.skill_id.clone(),
                decision: admission.decision,
            });
        }
        Ok(Self {
            invocation_id: invocation_id.into(),
            admission_id: admission.admission_id.clone(),
            skill_id: admission.skill_id.clone(),
            skill_version: admission.skill_version.clone(),
            session_id: admission.session_id.clone(),
            task_id: admission.task_id.clone(),
            worker_id: worker_id.into(),
            project_revision: project_revision.into(),
            environment_fingerprint: admission.environment_fingerprint.clone(),
            input_ref,
            output_ref: None,
            tool_call_ids: Vec::new(),
            evidence_ids: Vec::new(),
            outcome: None,
            invalidated_by: None,
            started_at: started_at.into(),
            completed_at: None,
        })
    }

    /// Links one mediated tool call. Returns `false` when the id is already
    /// linked (idempotent replay).
    pub fn record_tool_call(
        &mut self,
        tool_call_id: impl Into<String>,
        outcome: PolicyOutcome,
    ) -> bool {
        let call = SkillToolCall::new(tool_call_id, outcome);
        if self
            .tool_call_ids
            .iter()
            .any(|existing| existing.tool_call_id == call.tool_call_id)
        {
            return false;
        }
        self.tool_call_ids.push(call);
        true
    }

    /// Links one evidence item. Returns `false` when it is already linked.
    pub fn record_evidence(&mut self, evidence_id: impl Into<String>) -> bool {
        let evidence_id = evidence_id.into();
        if self.evidence_ids.contains(&evidence_id) {
            return false;
        }
        self.evidence_ids.push(evidence_id);
        true
    }

    /// Records the final outcome.
    ///
    /// # Errors
    ///
    /// Returns [`SkillInvocationError::AlreadyCompleted`] when an outcome is
    /// already recorded.
    pub fn complete(
        &mut self,
        outcome: InvocationOutcome,
        output_ref: Option<String>,
        at: impl Into<String>,
    ) -> Result<(), SkillInvocationError> {
        if self.outcome.is_some() {
            return Err(SkillInvocationError::AlreadyCompleted {
                invocation_id: self.invocation_id.clone(),
            });
        }
        self.outcome = Some(outcome);
        self.output_ref = output_ref;
        self.completed_at = Some(at.into());
        Ok(())
    }

    /// Invalidates the record when either bound identity changed.
    ///
    /// This is the local projection of the evidence dependency rule (TA §23,
    /// BS §5.7.4): a changed fingerprint or revision cannot support completion
    /// from this record. Returns `true` when this call set the invalidation.
    pub fn invalidate_if_changed(
        &mut self,
        environment_fingerprint: &str,
        project_revision: &str,
    ) -> bool {
        if self.invalidated_by.is_some() {
            return false;
        }
        let mut causes = Vec::new();
        if environment_fingerprint != self.environment_fingerprint {
            causes.push(format!(
                "environment fingerprint changed from {} to {environment_fingerprint}",
                self.environment_fingerprint
            ));
        }
        if project_revision != self.project_revision {
            causes.push(format!(
                "project revision changed from {} to {project_revision}",
                self.project_revision
            ));
        }
        if causes.is_empty() {
            return false;
        }
        self.invalidated_by = Some(causes.join("; "));
        true
    }

    /// Whether the record still supports completion.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.invalidated_by.is_none()
    }
}
