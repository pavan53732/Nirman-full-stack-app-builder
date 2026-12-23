//! `ReasoningArtifact`: the structured output of one reasoning cycle
//! (schemas §1.27; owner BS §66.2; projected at TA §71.3).
//!
//! The artifact is declarative. It holds no model reasoning text; a
//! `selectionBasis` must cite evidence, a constraint, a failure signature, or
//! policy, never bare prose, and [`ReasoningArtifact::validate`] rejects a
//! basis that cites nothing (TA §71.3).

use std::fmt;

use crate::model_event::ActionArgument;

/// What kind of authority a selection basis cites.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionBasisKind {
    /// An evidence record.
    Evidence,
    /// An active constraint.
    Constraint,
    /// A prior failure signature.
    FailureSignature,
    /// A policy decision.
    Policy,
}

impl SelectionBasisKind {
    /// The canonical token (`evidence | constraint | failure_signature | policy`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Evidence => "evidence",
            Self::Constraint => "constraint",
            Self::FailureSignature => "failure_signature",
            Self::Policy => "policy",
        }
    }
}

/// One cited basis for the selected strategy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionBasis {
    /// What kind of authority is cited.
    pub kind: SelectionBasisKind,
    /// The identity of the cited record.
    pub reference: String,
}

/// A strategy that was considered and rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlternativeStrategy {
    /// The strategy.
    pub strategy: String,
    /// Why it was rejected.
    pub rejection_reason: String,
}

/// The next action the artifact proposes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextAction {
    /// The capability to invoke.
    pub capability_id: String,
    /// The action arguments.
    pub arguments: Vec<ActionArgument>,
}

/// One validation step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationPlanEntry {
    /// The validation method.
    pub method: String,
    /// The surface it validates.
    pub target_surface: String,
}

/// The canonical `ReasoningArtifact` record.
///
/// `next_action` is `None` only when the cycle terminates without a proposed
/// action; a cycle that proposes an action always fills it.
#[derive(Debug, Clone, PartialEq)]
pub struct ReasoningArtifact {
    /// `artifactId`.
    pub artifact_id: String,
    /// `cycleId`.
    pub cycle_id: String,
    /// `taskId`.
    pub task_id: String,
    /// `producedAtEventId`.
    pub produced_at_event_id: u64,
    /// `objective`.
    pub objective: String,
    /// `assumptions`.
    pub assumptions: Vec<String>,
    /// `activeConstraints`.
    pub active_constraints: Vec<String>,
    /// `lockedDecisions`.
    pub locked_decisions: Vec<String>,
    /// `hypotheses`.
    pub hypotheses: Vec<String>,
    /// `alternativesConsidered`.
    pub alternatives_considered: Vec<AlternativeStrategy>,
    /// `selectedStrategy`.
    pub selected_strategy: String,
    /// `selectionBasis`.
    pub selection_basis: Vec<SelectionBasis>,
    /// `confidence`.
    pub confidence: f64,
    /// `uncertainties`.
    pub uncertainties: Vec<String>,
    /// `expectedEffect`.
    pub expected_effect: String,
    /// `nextAction`.
    pub next_action: Option<NextAction>,
    /// `requiredCapabilities`.
    pub required_capabilities: Vec<String>,
    /// `delegationPlan`.
    pub delegation_plan: Vec<String>,
    /// `validationPlan`.
    pub validation_plan: Vec<ValidationPlanEntry>,
}

/// Why an artifact is inadmissible.
#[derive(Debug, Clone, PartialEq)]
pub enum ArtifactDefect {
    /// The artifact names no selected strategy.
    MissingSelectedStrategy,
    /// The artifact cites no selection basis.
    EmptySelectionBasis,
    /// A selection basis cites an empty reference.
    EmptyBasisReference {
        /// The basis kind.
        kind: SelectionBasisKind,
    },
    /// The confidence is not a finite value in `0.0..=1.0`.
    InvalidConfidence {
        /// The offending value.
        value: f64,
    },
}

impl fmt::Display for ArtifactDefect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingSelectedStrategy => formatter.write_str("no strategy is selected"),
            Self::EmptySelectionBasis => formatter.write_str("the selection basis is empty"),
            Self::EmptyBasisReference { kind } => {
                write!(formatter, "a {} basis cites nothing", kind.as_str())
            }
            Self::InvalidConfidence { value } => {
                write!(formatter, "confidence {value} is not in 0.0..=1.0")
            }
        }
    }
}

impl std::error::Error for ArtifactDefect {}

impl ReasoningArtifact {
    /// Enforce the structural admissibility rules of TA §71.3.
    pub fn validate(&self) -> Result<(), ArtifactDefect> {
        if self.selected_strategy.trim().is_empty() {
            return Err(ArtifactDefect::MissingSelectedStrategy);
        }
        if self.selection_basis.is_empty() {
            return Err(ArtifactDefect::EmptySelectionBasis);
        }
        for basis in &self.selection_basis {
            if basis.reference.trim().is_empty() {
                return Err(ArtifactDefect::EmptyBasisReference { kind: basis.kind });
            }
        }
        if !self.confidence.is_finite() || !(0.0..=1.0).contains(&self.confidence) {
            return Err(ArtifactDefect::InvalidConfidence {
                value: self.confidence,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artifact() -> ReasoningArtifact {
        ReasoningArtifact {
            artifact_id: "artifact-1".to_owned(),
            cycle_id: "cycle-1".to_owned(),
            task_id: "task-1".to_owned(),
            produced_at_event_id: 4,
            objective: "fix the build".to_owned(),
            assumptions: vec![],
            active_constraints: vec![],
            locked_decisions: vec![],
            hypotheses: vec!["h-1".to_owned()],
            alternatives_considered: vec![],
            selected_strategy: "patch the parser".to_owned(),
            selection_basis: vec![SelectionBasis {
                kind: SelectionBasisKind::Evidence,
                reference: "ev-1".to_owned(),
            }],
            confidence: 0.7,
            uncertainties: vec![],
            expected_effect: "the test passes".to_owned(),
            next_action: None,
            required_capabilities: vec![],
            delegation_plan: vec![],
            validation_plan: vec![],
        }
    }

    #[test]
    fn a_based_artifact_is_admissible() {
        assert_eq!(artifact().validate(), Ok(()));
    }

    #[test]
    fn a_basis_that_cites_nothing_is_inadmissible() {
        let mut value = artifact();
        value.selection_basis.clear();
        assert_eq!(value.validate(), Err(ArtifactDefect::EmptySelectionBasis));

        let mut value = artifact();
        value.selection_basis[0].reference.clear();
        assert_eq!(
            value.validate(),
            Err(ArtifactDefect::EmptyBasisReference {
                kind: SelectionBasisKind::Evidence
            })
        );
    }

    #[test]
    fn strategy_and_confidence_are_checked() {
        let mut value = artifact();
        value.selected_strategy = "  ".to_owned();
        assert_eq!(
            value.validate(),
            Err(ArtifactDefect::MissingSelectedStrategy)
        );

        let mut value = artifact();
        value.confidence = 1.5;
        assert_eq!(
            value.validate(),
            Err(ArtifactDefect::InvalidConfidence { value: 1.5 })
        );

        let mut value = artifact();
        value.confidence = f64::NAN;
        assert!(matches!(
            value.validate(),
            Err(ArtifactDefect::InvalidConfidence { .. })
        ));
    }

    #[test]
    fn basis_kinds_use_the_canonical_tokens() {
        assert_eq!(SelectionBasisKind::Evidence.as_str(), "evidence");
        assert_eq!(SelectionBasisKind::Constraint.as_str(), "constraint");
        assert_eq!(
            SelectionBasisKind::FailureSignature.as_str(),
            "failure_signature"
        );
        assert_eq!(SelectionBasisKind::Policy.as_str(), "policy");
    }
}
