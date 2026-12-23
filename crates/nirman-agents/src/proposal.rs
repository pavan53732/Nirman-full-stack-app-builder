//! `AgentProposal` construction and the frontier-first anchor rule
//! (schemas §2.43; owner TA §58.3; TA §58.2, §71.4).
//!
//! The worker proposes; the supervisor's kernel decides. A proposal therefore
//! carries no policy, transaction, or evidence status: those fields are
//! authority-owned and stay unset until an authority fills them.
//!
//! A mutation proposal must name both the frontier item it targets and the
//! evidence motivating it. [`AgentProposal::validate`] rejects one that omits
//! either, so an unanchored mutation is never emitted.

use std::fmt;

use crate::model_event::{ActionArgument, ActionKind};

/// What the proposal would invoke and whether it mutates the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionType {
    /// Whether the action observes or mutates.
    pub kind: ActionKind,
    /// The capability identity.
    pub capability_id: String,
}

/// Why a proposal was rejected before emission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalRejection {
    /// A mutation proposal names no target frontier item.
    MissingTargetFrontierItem,
    /// A mutation proposal names no motivating evidence.
    MissingMotivatingEvidence,
    /// The proposal names no capability.
    EmptyCapabilityId,
}

impl ProposalRejection {
    /// A stable token for an exit reason or a log line.
    pub fn code(self) -> &'static str {
        match self {
            Self::MissingTargetFrontierItem => "MISSING_TARGET_FRONTIER_ITEM",
            Self::MissingMotivatingEvidence => "MISSING_MOTIVATING_EVIDENCE",
            Self::EmptyCapabilityId => "EMPTY_CAPABILITY_ID",
        }
    }
}

impl fmt::Display for ProposalRejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingTargetFrontierItem => {
                formatter.write_str("a mutation proposal must name a target frontier item")
            }
            Self::MissingMotivatingEvidence => {
                formatter.write_str("a mutation proposal must name motivating evidence")
            }
            Self::EmptyCapabilityId => formatter.write_str("the proposal names no capability"),
        }
    }
}

impl std::error::Error for ProposalRejection {}

/// The canonical `AgentProposal` record as a worker builds it.
///
/// The four status fields are `None` because only the supervisor's kernel and
/// authorities may set them; the worker never decides policy, a transaction
/// outcome, or an evidence outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentProposal {
    /// `proposal_id`.
    pub proposal_id: String,
    /// `source_provider`.
    pub source_provider: String,
    /// `source_worker`.
    pub source_worker: String,
    /// `input_revision`.
    pub input_revision: String,
    /// `action_type`.
    pub action_type: ActionType,
    /// `action_arguments`.
    pub action_arguments: Vec<ActionArgument>,
    /// `expected_observation`.
    pub expected_observation: String,
    /// `target_frontier_item_id`.
    pub target_frontier_item_id: Option<String>,
    /// `motivating_evidence_id`.
    pub motivating_evidence_id: Option<String>,
    /// `required_capabilities`.
    pub required_capabilities: Vec<String>,
    /// `risk_class`.
    pub risk_class: Option<String>,
    /// `schema_status`; authority-owned.
    pub schema_status: Option<String>,
    /// `policy_status`; authority-owned.
    pub policy_status: Option<String>,
    /// `transaction_status`; authority-owned.
    pub transaction_status: Option<String>,
    /// `evidence_status`; authority-owned.
    pub evidence_status: Option<String>,
}

impl AgentProposal {
    /// Enforce the frontier-first anchor rule before the proposal is emitted.
    pub fn validate(&self) -> Result<(), ProposalRejection> {
        if self.action_type.capability_id.trim().is_empty() {
            return Err(ProposalRejection::EmptyCapabilityId);
        }
        if self.action_type.kind.is_mutation() {
            if !names_something(&self.target_frontier_item_id) {
                return Err(ProposalRejection::MissingTargetFrontierItem);
            }
            if !names_something(&self.motivating_evidence_id) {
                return Err(ProposalRejection::MissingMotivatingEvidence);
            }
        }
        Ok(())
    }
}

/// Whether an optional anchor is present and non-blank.
fn names_something(anchor: &Option<String>) -> bool {
    anchor
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proposal(kind: ActionKind) -> AgentProposal {
        AgentProposal {
            proposal_id: "proposal-1".to_owned(),
            source_provider: "provider-1".to_owned(),
            source_worker: "worker-1".to_owned(),
            input_revision: "rev-1".to_owned(),
            action_type: ActionType {
                kind,
                capability_id: "edit_file".to_owned(),
            },
            action_arguments: vec![ActionArgument {
                name: "path".to_owned(),
                value: "src/main.kt".to_owned(),
            }],
            expected_observation: "the test compiles".to_owned(),
            target_frontier_item_id: None,
            motivating_evidence_id: None,
            required_capabilities: vec!["edit_file".to_owned()],
            risk_class: Some("workspace_write".to_owned()),
            schema_status: None,
            policy_status: None,
            transaction_status: None,
            evidence_status: None,
        }
    }

    #[test]
    fn an_observation_proposal_needs_no_frontier_anchor() {
        assert_eq!(proposal(ActionKind::Observation).validate(), Ok(()));
    }

    #[test]
    fn a_mutation_proposal_missing_both_anchors_is_rejected() {
        assert_eq!(
            proposal(ActionKind::Mutation).validate(),
            Err(ProposalRejection::MissingTargetFrontierItem)
        );
    }

    #[test]
    fn a_mutation_proposal_missing_evidence_is_rejected() {
        let mut value = proposal(ActionKind::Mutation);
        value.target_frontier_item_id = Some("frontier-1".to_owned());
        assert_eq!(
            value.validate(),
            Err(ProposalRejection::MissingMotivatingEvidence)
        );
    }

    #[test]
    fn a_fully_anchored_mutation_proposal_is_admitted() {
        let mut value = proposal(ActionKind::Mutation);
        value.target_frontier_item_id = Some("frontier-1".to_owned());
        value.motivating_evidence_id = Some("ev-1".to_owned());
        assert_eq!(value.validate(), Ok(()));
    }

    #[test]
    fn a_blank_anchor_is_not_an_anchor() {
        let mut value = proposal(ActionKind::Mutation);
        value.target_frontier_item_id = Some("   ".to_owned());
        value.motivating_evidence_id = Some("ev-1".to_owned());
        assert_eq!(
            value.validate(),
            Err(ProposalRejection::MissingTargetFrontierItem)
        );
    }

    #[test]
    fn a_proposal_without_a_capability_is_rejected() {
        let mut value = proposal(ActionKind::Observation);
        value.action_type.capability_id.clear();
        assert_eq!(value.validate(), Err(ProposalRejection::EmptyCapabilityId));
    }

    #[test]
    fn status_fields_stay_authority_owned() {
        let value = proposal(ActionKind::Observation);
        assert!(value.policy_status.is_none());
        assert!(value.transaction_status.is_none());
        assert!(value.evidence_status.is_none());
    }
}
