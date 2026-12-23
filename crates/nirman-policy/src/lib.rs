//! `nirman-policy` — `PolicyAuthority`, the sandbox profiles of build spec
//! §26.5, the risk classes of §23.7, and the network categories of technical
//! architecture §9.3 (TA §57.1).
//!
//! The engine is deterministic and deny-by-default. It evaluates a
//! [`PolicyRequest`] against explicit rules and returns a [`PolicyDecision`].
//! Rule precedence is fixed: **deny > ask > allow**. An allow rule can never
//! override an explicit deny rule, and no worker role, sandbox profile, or
//! model output can change that precedence.
//!
//! On top of the engine, the crate carries the policy-side contracts of the
//! M21 and M31 milestones: policy-bound approvals bound to one exact action
//! ([`ApprovalGatePolicyEngine`], [`DestructiveActionConfirmationFlow`]), the
//! single Autonomous-build execution policy ([`AutonomousBuildPolicy`]), and
//! truthful goal termination ([`TerminationCoordinator`]) with the five
//! goal-level terminal conditions of build spec §27.10. None of these
//! executes an operation or commits authoritative state.
//!
//! Scope note: this crate is the policy foundation. It does not execute
//! operations, grant permissions, or persist decisions; those belong to the
//! control plane that calls it.

mod approval;
mod autonomous;
mod command;
mod engine;
mod error;
mod network;
mod path;
mod request;
mod risk;
mod sandbox;
mod termination;

pub use approval::{
    ApprovalBinding, ApprovalChoice, ApprovalContext, ApprovalEventKind, ApprovalExpiryClock,
    ApprovalExpiryError, ApprovalExpiryReason, ApprovalGateDecision, ApprovalGatePolicyEngine,
    ApprovalGrant, ApprovalIdentity, ApprovalRequest, ApprovalScope,
    DestructiveActionConfirmationFlow,
};
pub use autonomous::{
    AutonomousActionClass, AutonomousBuildPolicy, EXECUTION_PROFILE_ID_PREFIX,
    EXECUTION_PROFILE_NAMESPACE, PolicyBoundary,
};
pub use command::CommandViolation;
pub use engine::{PolicyEngine, RiskClassifier, classify_risk};
pub use error::PolicyError;
pub use network::NetworkCategory;
pub use path::is_protected_path;
pub use request::{OperationKind, PolicyDecision, PolicyRequest};
pub use risk::RiskClass;
pub use sandbox::SandboxProfile;
pub use termination::{
    CompletionClassification, GoalLevelTerminalCondition, GoalObservation, GoalTermination,
    RemainingRequirement, RequirementDecision, StopAdmission, StopProposal, TerminationCoordinator,
    TerminationVerdict, UsageDeadline,
};

/// The decision set fixed by build spec §26.5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PolicyOutcome {
    /// The operation proceeds.
    Allow,
    /// The operation waits for a user decision.
    Ask,
    /// The operation is refused.
    Deny,
}

impl PolicyOutcome {
    /// The name used in logs and evidence.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "ALLOW",
            Self::Ask => "ASK",
            Self::Deny => "DENY",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PolicyOutcome;

    #[test]
    fn outcome_names_are_stable() {
        assert_eq!(PolicyOutcome::Allow.as_str(), "ALLOW");
        assert_eq!(PolicyOutcome::Ask.as_str(), "ASK");
        assert_eq!(PolicyOutcome::Deny.as_str(), "DENY");
    }
}
