//! `AgentReasoningEngine`: drives one reasoning cycle and emits the structured
//! artifact and proposed action (TA §71.1–§71.4).
//!
//! The engine is a pure message transformer. It consumes a `CYCLE_INPUT`,
//! accumulates approved `MODEL_EVENT` artifacts, and produces a
//! `ReasoningArtifact` plus, when the cycle proposes one, an `AgentProposal`.
//! It has no authority: it never decides policy, writes the ledger, calls a
//! provider, or touches a file, socket, or process.
//!
//! The cycle the engine drives follows the canonical thirteen-stage machine of
//! TA §71.4 (ADR-230). The reasoner walks only the forward chain
//! `OBSERVE -> UNDERSTAND -> HYPOTHESIZE -> STRATEGIZE -> SELECT -> AUTHORIZE`
//! and stops there: `AUTHORIZE -> EXECUTE` is reachable exclusively through
//! [`CycleReasoner::observe_authorization`] answering with a granted
//! authorization, so no artifact a model stream carries can drive the cycle
//! into `EXECUTE`. The gate is a local admission predicate over the reasoner's
//! own inputs, not a second reasoner and not an authority.
//!
//! The reasoner binds to the canonical stage *tokens* and not to
//! `nirman-kernel`'s `CycleStage` type because TA §57.1 fixes
//! `nirman-agents`' dependencies to `nirman-domain` and `nirman-worker-ipc`
//! only: `NirmanWorker.exe` links this crate and nothing else, and reaching
//! into `nirman-kernel` would transitively link the policy engine and the
//! evidence crate into the worker binary, which §3.5 and §57.1 forbid.

use std::fmt;

use crate::artifact::{
    AlternativeStrategy, ArtifactDefect, NextAction, ReasoningArtifact, SelectionBasis,
    SelectionBasisKind, ValidationPlanEntry,
};
use crate::cycle::CycleInput;
use crate::model_call::{ModelCall, ModelCallPurpose};
use crate::model_event::{
    ActionKind, ModelEvent, ModelEventOutcome, ModelEventType, StructuredArtifact,
};
use crate::proposal::{ActionType, AgentProposal, ProposalRejection};

/// Why a reasoning operation failed. Every variant has a stable token suitable
/// for an `EXIT` reason or a log line.
#[derive(Debug, Clone, PartialEq)]
pub enum ReasoningError {
    /// A `CYCLE_INPUT` payload is missing a required field.
    MalformedCycleInput {
        /// The field that is missing or malformed.
        field: String,
    },
    /// A `MODEL_EVENT` payload is missing a required field.
    MalformedModelEvent {
        /// The field that is missing or malformed.
        field: String,
    },
    /// A `MODEL_EVENT` type token is not canonical.
    UnknownEventType {
        /// The offending token.
        token: String,
    },
    /// A structured artifact kind is not recognized.
    UnknownArtifactKind {
        /// The offending kind.
        kind: String,
    },
    /// No cycle has begun.
    CycleNotStarted,
    /// The model stream has not completed.
    CycleNotComplete,
    /// The model reported a failure.
    ModelFailed {
        /// The provider or gateway message.
        message: String,
    },
    /// The model request was cancelled.
    ModelCancelled,
    /// No strategy was selected.
    MissingSelectedStrategy,
    /// No confidence was stated.
    MissingConfidence,
    /// The confidence is not a finite value in `0.0..=1.0`.
    InvalidConfidence {
        /// The offending value.
        value: f64,
    },
    /// The selection basis cites nothing admissible.
    InadmissibleSelectionBasis,
    /// The proposal was rejected before emission.
    ProposalRejected(ProposalRejection),
    /// A supervisor message arrived out of order.
    ProtocolViolation {
        /// What the worker expected.
        expected: String,
        /// What arrived.
        actual: String,
    },
}

impl ReasoningError {
    /// A stable token for an exit reason or a log line.
    pub fn code(&self) -> &'static str {
        match self {
            Self::MalformedCycleInput { .. } => "MALFORMED_CYCLE_INPUT",
            Self::MalformedModelEvent { .. } => "MALFORMED_MODEL_EVENT",
            Self::UnknownEventType { .. } => "UNKNOWN_MODEL_EVENT_TYPE",
            Self::UnknownArtifactKind { .. } => "UNKNOWN_ARTIFACT_KIND",
            Self::CycleNotStarted => "CYCLE_NOT_STARTED",
            Self::CycleNotComplete => "CYCLE_NOT_COMPLETE",
            Self::ModelFailed { .. } => "MODEL_FAILED",
            Self::ModelCancelled => "MODEL_CANCELLED",
            Self::MissingSelectedStrategy => "MISSING_SELECTED_STRATEGY",
            Self::MissingConfidence => "MISSING_CONFIDENCE",
            Self::InvalidConfidence { .. } => "INVALID_CONFIDENCE",
            Self::InadmissibleSelectionBasis => "INADMISSIBLE_SELECTION_BASIS",
            Self::ProposalRejected(rejection) => rejection.code(),
            Self::ProtocolViolation { .. } => "PROTOCOL_VIOLATION",
        }
    }
}

impl fmt::Display for ReasoningError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedCycleInput { field } => {
                write!(
                    formatter,
                    "CYCLE_INPUT field `{field}` is missing or malformed"
                )
            }
            Self::MalformedModelEvent { field } => {
                write!(
                    formatter,
                    "MODEL_EVENT field `{field}` is missing or malformed"
                )
            }
            Self::UnknownEventType { token } => {
                write!(formatter, "unknown model event type `{token}`")
            }
            Self::UnknownArtifactKind { kind } => {
                write!(formatter, "unknown structured artifact kind `{kind}`")
            }
            Self::CycleNotStarted => formatter.write_str("no reasoning cycle has begun"),
            Self::CycleNotComplete => formatter.write_str("the model stream has not completed"),
            Self::ModelFailed { message } => write!(formatter, "the model call failed: {message}"),
            Self::ModelCancelled => formatter.write_str("the model call was cancelled"),
            Self::MissingSelectedStrategy => formatter.write_str("no strategy was selected"),
            Self::MissingConfidence => formatter.write_str("no confidence was stated"),
            Self::InvalidConfidence { value } => {
                write!(formatter, "confidence {value} is not in 0.0..=1.0")
            }
            Self::InadmissibleSelectionBasis => {
                formatter.write_str("the selection basis cites nothing admissible")
            }
            Self::ProposalRejected(rejection) => {
                write!(formatter, "proposal rejected: {rejection}")
            }
            Self::ProtocolViolation { expected, actual } => {
                write!(formatter, "expected {expected}, received {actual}")
            }
        }
    }
}

impl std::error::Error for ReasoningError {}

impl From<ArtifactDefect> for ReasoningError {
    fn from(defect: ArtifactDefect) -> Self {
        match defect {
            ArtifactDefect::MissingSelectedStrategy => Self::MissingSelectedStrategy,
            ArtifactDefect::EmptySelectionBasis | ArtifactDefect::EmptyBasisReference { .. } => {
                Self::InadmissibleSelectionBasis
            }
            ArtifactDefect::InvalidConfidence { value } => Self::InvalidConfidence { value },
        }
    }
}

/// The structured output of one completed cycle.
#[derive(Debug, Clone, PartialEq)]
pub struct CycleOutcome {
    /// The reasoning artifact.
    pub artifact: ReasoningArtifact,
    /// The proposed action, when the artifact proposes one.
    pub proposal: Option<AgentProposal>,
}

/// The abstraction a reasoning engine implements.
pub trait AgentReasoningEngine {
    /// Start a cycle from a re-grounded input and return the model call it
    /// needs.
    fn begin_cycle(&mut self, input: &CycleInput) -> ModelCall;

    /// Observe one normalized model event.
    fn observe(&mut self, event: &ModelEvent) -> Result<ModelEventOutcome, ReasoningError>;

    /// Finish the cycle and produce the structured artifact and proposal.
    fn finish_cycle(&mut self) -> Result<CycleOutcome, ReasoningError>;
}

/// The deterministic structured-reasoning engine.
/// The forward chain the reasoner itself may walk, in the canonical TA §71.4
/// order. The chain stops at `AUTHORIZE`: `AUTHORIZE -> EXECUTE` is admitted
/// only by a granted [`CycleReasoner::observe_authorization`], and the
/// `DECIDE` branch selection belongs to the `ProgressEvaluator`, not here.
const FORWARD_CHAIN: [&str; 6] = [
    "OBSERVE",
    "UNDERSTAND",
    "HYPOTHESIZE",
    "STRATEGIZE",
    "SELECT",
    "AUTHORIZE",
];

/// The canonical `AUTHORIZE` stage token.
const AUTHORIZE_STAGE: &str = "AUTHORIZE";

/// The canonical `EXECUTE` stage token.
const EXECUTE_STAGE: &str = "EXECUTE";

/// The deterministic structured-reasoning engine.
#[derive(Debug, Default)]
pub struct CycleReasoner {
    input: Option<CycleInput>,
    artifacts: Vec<StructuredArtifact>,
    terminal: Option<ModelEventType>,
    produced_at_event_id: u64,
    /// The position in [`FORWARD_CHAIN`] the reasoner has reached.
    forward_position: usize,
    /// The authorization the `AUTHORIZE` stage was answered with, when it has
    /// been answered at all. `None` means the cycle still awaits `AUTHORIZE`
    /// and no `EXECUTE`-stage output exists.
    authorization: Option<bool>,
}

impl CycleReasoner {
    /// Create an idle engine.
    pub fn new() -> Self {
        Self::default()
    }

    /// Discard the current cycle.
    pub fn abort(&mut self) {
        self.input = None;
        self.artifacts.clear();
        self.terminal = None;
        self.produced_at_event_id = 0;
        self.forward_position = 0;
        self.authorization = None;
    }

    /// The structured artifacts recorded so far.
    pub fn artifacts(&self) -> &[StructuredArtifact] {
        &self.artifacts
    }

    /// The canonical token of the cycle stage the reasoner has reached
    /// (TA §71.4), or `None` once the cycle has terminated.
    ///
    /// The token is the canonical stage spelling — `OBSERVE`, `UNDERSTAND`,
    /// `HYPOTHESIZE`, `STRATEGIZE`, `SELECT`, `AUTHORIZE`, and `EXECUTE` only
    /// after a granted authorization. The reasoner never names a stage the
    /// canonical vocabulary does not.
    pub fn stage_token(&self) -> Option<&'static str> {
        if self.authorization == Some(true) {
            return Some(EXECUTE_STAGE);
        }
        Some(FORWARD_CHAIN[self.forward_position.min(FORWARD_CHAIN.len() - 1)])
    }

    /// Whether the cycle's `AUTHORIZE` stage was answered with a granted
    /// authorization.
    ///
    /// This is the sole precondition for any `EXECUTE`-stage output: a denied
    /// or unanswered `AUTHORIZE` leaves it `false`.
    pub fn execution_authorized(&self) -> bool {
        self.authorization == Some(true)
    }

    /// Record the `AUTHORIZE` decision for the cycle's selected action.
    ///
    /// `granted` answers whether the deterministic policy authority granted
    /// the selected action. Only a granted answer admits `EXECUTE`; a denial
    /// returns the cycle to `STRATEGIZE`, the canonical
    /// `AUTHORIZE -> STRATEGIZE` edge, and no `EXECUTE`-stage output can then
    /// be emitted for this cycle.
    ///
    /// # Errors
    ///
    /// Returns [`ReasoningError::CycleNotStarted`] when no cycle is open.
    pub fn observe_authorization(&mut self, granted: bool) -> Result<&'static str, ReasoningError> {
        if self.input.is_none() {
            return Err(ReasoningError::CycleNotStarted);
        }
        // AUTHORIZE is reachable only from SELECT; the walk to that stage is
        // the reasoner's own forward chain and never passes AUTHORIZE.
        self.advance_to(AUTHORIZE_STAGE);
        self.authorization = Some(granted);
        if granted {
            Ok(EXECUTE_STAGE)
        } else {
            // The canonical AUTHORIZE -> STRATEGIZE edge.
            self.forward_position = FORWARD_CHAIN
                .iter()
                .position(|stage| *stage == "STRATEGIZE")
                .unwrap_or(0);
            Ok("STRATEGIZE")
        }
    }

    /// The `EXECUTE`-stage artifact: the action the cycle selected, available
    /// only when the `AUTHORIZE` stage was answered with a granted
    /// authorization.
    ///
    /// `None` while the cycle awaits `AUTHORIZE` and `None` after a denial; no
    /// artifact of the `EXECUTE` stage can be emitted on either path.
    pub fn execute_stage_action(&self) -> Option<&StructuredArtifact> {
        if !self.execution_authorized() {
            return None;
        }
        self.action_artifact()
    }

    /// The action artifact of the cycle: the last action the model proposed.
    fn action_artifact(&self) -> Option<&StructuredArtifact> {
        self.artifacts
            .iter()
            .rev()
            .find(|artifact| matches!(artifact, StructuredArtifact::Action { .. }))
    }

    /// The frontier anchors of the selected action, when it is a mutation.
    ///
    /// `None` is an observation proposal, which needs no anchor (TA §58.2).
    fn selected_mutation_anchors(&self) -> Option<(&str, &str)> {
        match self.action_artifact() {
            Some(StructuredArtifact::Action {
                kind: ActionKind::Mutation,
                target_frontier_item_id,
                motivating_evidence_id,
                ..
            }) => Some((
                target_frontier_item_id.as_deref().unwrap_or(""),
                motivating_evidence_id.as_deref().unwrap_or(""),
            )),
            _ => None,
        }
    }

    /// Whether the selected action is a mutation whose frontier anchors are
    /// both present (TA §58.2; BS §52.3).
    ///
    /// A mutation proposal without both anchors is refused before any policy
    /// decision: the frontier-first rule admits no unanchored mutation.
    pub fn selected_mutation_is_anchored(&self) -> bool {
        match self.selected_mutation_anchors() {
            None => true,
            Some((target, evidence)) => !target.is_empty() && !evidence.is_empty(),
        }
    }

    /// Advance the reasoner forward along the canonical chain of TA §71.4
    /// until it reaches `target`.
    ///
    /// The chain stops at `AUTHORIZE`: the only edge into `EXECUTE` is
    /// [`CycleReasoner::observe_authorization`] with a granted answer, so no
    /// artifact can drive the cycle into `EXECUTE`.
    fn advance_to(&mut self, target: &'static str) {
        let Some(target_position) = FORWARD_CHAIN.iter().position(|stage| *stage == target) else {
            return;
        };
        if self.forward_position < target_position {
            self.forward_position = target_position;
        }
    }
}

/// The purpose the cycle's opening model call names, declared from the input
/// the supervisor re-grounded.
///
/// A cycle with no hypothesis has nothing to compare and forms one; a cycle
/// whose hypotheses carry no rejected strategy compares strategies; a cycle
/// that already rejected a strategy selects among the ones remaining. The
/// purpose is named here, on the call, and is never guessed by the
/// constructor from whichever lists happen to be empty.
fn opening_purpose(input: &CycleInput) -> ModelCallPurpose {
    if input.hypotheses.is_empty() {
        ModelCallPurpose::Hypothesize
    } else if input.rejected_strategies.is_empty() {
        ModelCallPurpose::Strategize
    } else {
        ModelCallPurpose::Select
    }
}

impl AgentReasoningEngine for CycleReasoner {
    fn begin_cycle(&mut self, input: &CycleInput) -> ModelCall {
        self.input = Some(input.clone());
        self.artifacts.clear();
        self.terminal = None;
        self.produced_at_event_id = 0;
        self.forward_position = 0;
        self.authorization = None;
        ModelCall::for_purpose(opening_purpose(input), input)
    }

    fn observe(&mut self, event: &ModelEvent) -> Result<ModelEventOutcome, ReasoningError> {
        if self.input.is_none() {
            return Err(ReasoningError::CycleNotStarted);
        }
        self.produced_at_event_id = self.produced_at_event_id.max(event.sequence);
        match event.event_type {
            ModelEventType::Failed => {
                self.terminal = Some(ModelEventType::Failed);
                return Err(ReasoningError::ModelFailed {
                    message: event.error.clone().unwrap_or_default(),
                });
            }
            ModelEventType::Cancelled => {
                self.terminal = Some(ModelEventType::Cancelled);
                return Err(ReasoningError::ModelCancelled);
            }
            ModelEventType::Completed => {
                self.terminal = Some(ModelEventType::Completed);
                if let Some(artifact) = &event.artifact {
                    self.artifacts.push(artifact.clone());
                }
                // The terminal event ends the stream whether or not it also
                // carried content; a consumer that only advances on
                // `Terminal` would otherwise wait forever.
                return Ok(ModelEventOutcome::Terminal);
            }
            _ => {}
        }
        if let Some(artifact) = &event.artifact {
            self.artifacts.push(artifact.clone());
            // The artifact names the cycle stage it belongs to, and the kernel
            // reducer is advanced along its own legal edges to that stage.
            match artifact {
                StructuredArtifact::Hypothesis { .. } => {
                    self.advance_to("HYPOTHESIZE");
                }
                StructuredArtifact::Strategy { .. } => {
                    self.advance_to("STRATEGIZE");
                }
                _ => {}
            }
            Ok(ModelEventOutcome::Artifact(artifact.clone()))
        } else {
            Ok(ModelEventOutcome::Discarded {
                event_type: event.event_type,
            })
        }
    }

    fn finish_cycle(&mut self) -> Result<CycleOutcome, ReasoningError> {
        let input = self.input.clone().ok_or(ReasoningError::CycleNotStarted)?;
        if self.terminal != Some(ModelEventType::Completed) {
            return Err(ReasoningError::CycleNotComplete);
        }

        let (selected_strategy, cited_evidence_ids) = self
            .artifacts
            .iter()
            .rev()
            .find_map(|artifact| match artifact {
                StructuredArtifact::Strategy {
                    strategy,
                    evidence_ids,
                    ..
                } => Some((strategy.clone(), evidence_ids.clone())),
                _ => None,
            })
            .ok_or(ReasoningError::MissingSelectedStrategy)?;

        let confidence = self
            .artifacts
            .iter()
            .rev()
            .find_map(|artifact| match artifact {
                StructuredArtifact::Confidence { value } => Some(*value),
                _ => None,
            })
            .ok_or(ReasoningError::MissingConfidence)?;
        if !confidence.is_finite() || !(0.0..=1.0).contains(&confidence) {
            return Err(ReasoningError::InvalidConfidence { value: confidence });
        }

        // The evidence the cycle holds: the `Evidence` artifacts of this cycle
        // and the prior observations the input re-grounded.
        let known_evidence: Vec<String> = self
            .artifacts
            .iter()
            .filter_map(|artifact| match artifact {
                StructuredArtifact::Evidence { evidence_id, .. } => Some(evidence_id.clone()),
                _ => None,
            })
            .chain(
                input
                    .prior_observations
                    .iter()
                    .map(|observation| observation.observation_id.clone()),
            )
            .collect();

        // The selection basis is the selected strategy's own: the evidence that
        // strategy cites, verified against the evidence the cycle holds. A
        // sibling artifact's evidence is not this strategy's basis, and a cited
        // identity that no artifact or prior observation holds is refused
        // rather than accepted as a justification (TA §71.3; BS §66.2).
        let mut selection_basis: Vec<SelectionBasis> = Vec::new();
        if cited_evidence_ids.is_empty() {
            // The strategy cites no evidence of its own: the basis is the
            // evidence this cycle actually observed. The strategy's own
            // citation is preferred whenever it carries one.
            for evidence_id in &known_evidence {
                selection_basis.push(SelectionBasis {
                    kind: SelectionBasisKind::Evidence,
                    reference: evidence_id.clone(),
                });
            }
        }
        for evidence_id in &cited_evidence_ids {
            if !known_evidence.contains(evidence_id) {
                return Err(ReasoningError::InadmissibleSelectionBasis);
            }
            selection_basis.push(SelectionBasis {
                kind: SelectionBasisKind::Evidence,
                reference: evidence_id.clone(),
            });
        }
        for strategy in &input.rejected_strategies {
            if let Some(signature) = &strategy.failure_signature_id {
                selection_basis.push(SelectionBasis {
                    kind: SelectionBasisKind::FailureSignature,
                    reference: signature.clone(),
                });
            }
        }
        for constraint in &input.active_constraints {
            selection_basis.push(SelectionBasis {
                kind: SelectionBasisKind::Constraint,
                reference: constraint.clone(),
            });
        }
        if selection_basis.is_empty() {
            return Err(ReasoningError::InadmissibleSelectionBasis);
        }

        let mut hypotheses: Vec<String> = input
            .hypotheses
            .iter()
            .map(|hypothesis| hypothesis.hypothesis_id.clone())
            .collect();
        let mut uncertainties = Vec::new();
        let mut assumptions = Vec::new();
        let mut required_capabilities = Vec::new();
        let mut validation_plan = Vec::new();
        let mut expected_effect = String::new();
        for artifact in &self.artifacts {
            match artifact {
                StructuredArtifact::Hypothesis { hypothesis_id, .. } => {
                    if !hypotheses.contains(hypothesis_id) {
                        hypotheses.push(hypothesis_id.clone());
                    }
                }
                StructuredArtifact::Uncertainty { statement } => {
                    uncertainties.push(statement.clone());
                }
                StructuredArtifact::Assumption { statement } => {
                    assumptions.push(statement.clone());
                }
                StructuredArtifact::RequiredCapability { capability_id } => {
                    if !required_capabilities.contains(capability_id) {
                        required_capabilities.push(capability_id.clone());
                    }
                }
                StructuredArtifact::ValidationPlan {
                    method,
                    target_surface,
                } => validation_plan.push(ValidationPlanEntry {
                    method: method.clone(),
                    target_surface: target_surface.clone(),
                }),
                StructuredArtifact::ExpectedEffect { statement } => {
                    expected_effect.clone_from(statement);
                }
                _ => {}
            }
        }

        let next_action = self.action_artifact().and_then(|artifact| match artifact {
            StructuredArtifact::Action {
                capability_id,
                arguments,
                ..
            } => Some(NextAction {
                capability_id: capability_id.clone(),
                arguments: arguments.clone(),
            }),
            _ => None,
        });

        let alternatives_considered = input
            .rejected_strategies
            .iter()
            .map(|strategy| AlternativeStrategy {
                strategy: strategy.strategy.clone(),
                rejection_reason: strategy.rejection_reason.clone(),
            })
            .collect();

        let artifact = ReasoningArtifact {
            artifact_id: format!("artifact-{}-{}", input.cycle_id, self.produced_at_event_id),
            cycle_id: input.cycle_id.clone(),
            task_id: input.task_id.clone(),
            produced_at_event_id: self.produced_at_event_id,
            objective: input.goal.clone(),
            assumptions,
            active_constraints: input.active_constraints.clone(),
            locked_decisions: input.locked_decisions.clone(),
            hypotheses,
            alternatives_considered,
            selected_strategy,
            selection_basis,
            confidence,
            uncertainties,
            expected_effect: expected_effect.clone(),
            next_action,
            required_capabilities: required_capabilities.clone(),
            delegation_plan: Vec::new(),
            validation_plan,
        };
        artifact.validate()?;

        let proposal = if let Some(StructuredArtifact::Action {
            kind,
            capability_id,
            arguments,
            target_frontier_item_id,
            motivating_evidence_id,
            risk_class,
        }) = self.action_artifact()
        {
            let proposal = AgentProposal {
                proposal_id: format!("proposal-{}-{}", input.cycle_id, self.produced_at_event_id),
                source_provider: input.provider_id.clone(),
                source_worker: input.worker_id.clone(),
                input_revision: input.input_revision.clone(),
                action_type: ActionType {
                    kind: *kind,
                    capability_id: capability_id.clone(),
                },
                action_arguments: arguments.clone(),
                expected_observation: expected_effect,
                target_frontier_item_id: target_frontier_item_id.clone(),
                motivating_evidence_id: motivating_evidence_id.clone(),
                required_capabilities,
                risk_class: risk_class.clone(),
                schema_status: None,
                policy_status: None,
                transaction_status: None,
                evidence_status: None,
            };
            proposal
                .validate()
                .map_err(ReasoningError::ProposalRejected)?;
            Some(proposal)
        } else {
            None
        };

        // `SELECT` is complete and the cycle now awaits `AUTHORIZE`: the
        // reducer is walked along its own legal edges to that stage and no
        // further, so `EXECUTE` remains unreachable from anything the model
        // stream carried.
        self.advance_to(AUTHORIZE_STAGE);

        Ok(CycleOutcome { artifact, proposal })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cycle::{EffortGrantRef, EffortLevel, HypothesisRef};
    use crate::model_event::{ActionArgument, ActionKind};

    fn input() -> CycleInput {
        CycleInput {
            cycle_id: "cycle-1".to_owned(),
            task_id: "task-1".to_owned(),
            goal: "fix the failing test".to_owned(),
            task_context: vec![],
            prior_observations: vec![],
            hypotheses: vec![HypothesisRef {
                hypothesis_id: "h-1".to_owned(),
                statement: "the parser drops a field".to_owned(),
            }],
            rejected_strategies: vec![],
            pending_evidence_triggers: vec![],
            effort_grant: Some(EffortGrantRef {
                grant_id: "grant-1".to_owned(),
                effort_level: EffortLevel::Normal,
            }),
            active_constraints: vec![],
            locked_decisions: vec![],
            required_capabilities: vec![],
            worker_id: "worker-1".to_owned(),
            provider_id: "provider-1".to_owned(),
            input_revision: "rev-1".to_owned(),
        }
    }

    fn event(
        sequence: u64,
        event_type: ModelEventType,
        artifact: Option<StructuredArtifact>,
    ) -> ModelEvent {
        ModelEvent {
            request_id: "request-1".to_owned(),
            sequence,
            event_type,
            artifact,
            finish_reason: None,
            error: None,
        }
    }

    fn feed(reasoner: &mut CycleReasoner, artifacts: Vec<(u64, StructuredArtifact)>) {
        for (sequence, artifact) in artifacts {
            reasoner
                .observe(&event(sequence, ModelEventType::Started, Some(artifact)))
                .expect("artifact");
        }
    }

    fn strategy(name: &str, evidence_ids: &[&str]) -> StructuredArtifact {
        StructuredArtifact::Strategy {
            strategy: name.to_owned(),
            rationale: "the evidence points at it".to_owned(),
            evidence_ids: evidence_ids.iter().map(|id| (*id).to_owned()).collect(),
        }
    }

    fn evidence(evidence_id: &str) -> StructuredArtifact {
        StructuredArtifact::Evidence {
            evidence_id: evidence_id.to_owned(),
            summary: "the field is dropped".to_owned(),
        }
    }

    fn observation_action(anchors: bool) -> StructuredArtifact {
        StructuredArtifact::Action {
            kind: ActionKind::Observation,
            capability_id: "read_file".to_owned(),
            arguments: vec![ActionArgument {
                name: "path".to_owned(),
                value: "src/main.kt".to_owned(),
            }],
            target_frontier_item_id: anchors.then(|| "frontier-1".to_owned()),
            motivating_evidence_id: anchors.then(|| "ev-1".to_owned()),
            risk_class: None,
        }
    }

    #[test]
    fn a_complete_cycle_yields_an_artifact_and_a_proposal() {
        let mut reasoner = CycleReasoner::new();
        reasoner.begin_cycle(&input());
        feed(
            &mut reasoner,
            vec![
                (1, strategy("patch the parser", &["ev-1"])),
                (2, evidence("ev-1")),
                (3, StructuredArtifact::Confidence { value: 0.8 }),
                (
                    4,
                    StructuredArtifact::ExpectedEffect {
                        statement: "the test passes".to_owned(),
                    },
                ),
                (5, observation_action(false)),
            ],
        );
        assert_eq!(
            reasoner.observe(&event(6, ModelEventType::Completed, None)),
            Ok(ModelEventOutcome::Terminal)
        );

        let outcome = reasoner.finish_cycle().expect("outcome");
        assert_eq!(outcome.artifact.selected_strategy, "patch the parser");
        assert_eq!(outcome.artifact.confidence, 0.8);
        assert_eq!(outcome.artifact.produced_at_event_id, 6);
        assert_eq!(outcome.artifact.selection_basis.len(), 1);
        assert_eq!(
            outcome.artifact.selection_basis[0].kind,
            SelectionBasisKind::Evidence
        );
        assert!(outcome.artifact.next_action.is_some());
        let proposal = outcome.proposal.expect("proposal");
        assert_eq!(proposal.action_type.kind, ActionKind::Observation);
        assert!(proposal.policy_status.is_none());
        // The cycle stopped at AUTHORIZE: nothing in the model stream reached
        // EXECUTE.
        assert_eq!(reasoner.stage_token(), Some(AUTHORIZE_STAGE));
        assert!(reasoner.execute_stage_action().is_none());
    }

    #[test]
    fn execute_is_unreachable_without_a_granted_authorize() {
        let mut reasoner = CycleReasoner::new();
        reasoner.begin_cycle(&input());
        feed(
            &mut reasoner,
            vec![
                (1, strategy("patch the parser", &["ev-1"])),
                (2, evidence("ev-1")),
                (3, StructuredArtifact::Confidence { value: 0.8 }),
                (4, observation_action(false)),
            ],
        );
        reasoner
            .observe(&event(5, ModelEventType::Completed, None))
            .expect("terminal");
        reasoner.finish_cycle().expect("outcome");

        // No AUTHORIZE has been observed yet: EXECUTE is unreachable.
        assert!(!reasoner.execution_authorized());
        assert_ne!(reasoner.stage_token(), Some(EXECUTE_STAGE));
        assert!(reasoner.execute_stage_action().is_none());

        // A DENIED authorization returns the cycle to STRATEGIZE and still
        // neither reaches nor emits EXECUTE.
        assert_eq!(
            reasoner
                .observe_authorization(false)
                .expect("denial recorded"),
            "STRATEGIZE"
        );
        assert!(!reasoner.execution_authorized());
        assert_eq!(reasoner.stage_token(), Some("STRATEGIZE"));
        assert!(reasoner.execute_stage_action().is_none());

        // Only a GRANTED authorization admits EXECUTE.
        assert_eq!(
            reasoner
                .observe_authorization(true)
                .expect("grant recorded"),
            EXECUTE_STAGE
        );
        assert!(reasoner.execution_authorized());
        assert_eq!(reasoner.stage_token(), Some(EXECUTE_STAGE));
        assert!(reasoner.execute_stage_action().is_some());
    }

    #[test]
    fn a_cycle_cannot_finish_before_the_stream_completes() {
        let mut reasoner = CycleReasoner::new();
        reasoner.begin_cycle(&input());
        assert_eq!(
            reasoner.finish_cycle(),
            Err(ReasoningError::CycleNotComplete)
        );
    }

    #[test]
    fn an_unbased_selection_is_rejected() {
        let mut reasoner = CycleReasoner::new();
        reasoner.begin_cycle(&input());
        feed(
            &mut reasoner,
            vec![
                (1, strategy("guess", &[])),
                (2, StructuredArtifact::Confidence { value: 0.4 }),
            ],
        );
        reasoner
            .observe(&event(3, ModelEventType::Completed, None))
            .expect("terminal");
        assert_eq!(
            reasoner.finish_cycle(),
            Err(ReasoningError::InadmissibleSelectionBasis)
        );
    }

    #[test]
    fn a_missing_confidence_is_rejected() {
        let mut reasoner = CycleReasoner::new();
        reasoner.begin_cycle(&input());
        feed(
            &mut reasoner,
            vec![(1, strategy("patch", &["ev-1"])), (2, evidence("ev-1"))],
        );
        reasoner
            .observe(&event(3, ModelEventType::Completed, None))
            .expect("terminal");
        assert_eq!(
            reasoner.finish_cycle(),
            Err(ReasoningError::MissingConfidence)
        );
    }

    #[test]
    fn a_selection_citing_absent_evidence_is_refused() {
        let mut reasoner = CycleReasoner::new();
        reasoner.begin_cycle(&input());
        // The strategy cites an evidence identity the cycle does not hold: the
        // sibling `ev-1` artifact does not make `ev-absent` exist.
        feed(
            &mut reasoner,
            vec![
                (1, strategy("patch", &["ev-absent"])),
                (2, evidence("ev-1")),
                (3, StructuredArtifact::Confidence { value: 0.8 }),
            ],
        );
        reasoner
            .observe(&event(4, ModelEventType::Completed, None))
            .expect("terminal");
        assert_eq!(
            reasoner.finish_cycle(),
            Err(ReasoningError::InadmissibleSelectionBasis)
        );
    }

    #[test]
    fn a_sibling_strategys_citation_is_not_the_selected_basis() {
        let mut reasoner = CycleReasoner::new();
        reasoner.begin_cycle(&input());
        // Two strategies are offered; the selected one is the LAST strategy
        // artifact (selection reads the stream in order) and it cites nothing,
        // while an earlier sibling strategy cited `ev-1`. The sibling's
        // citation is not the selected strategy's basis, so the basis is the
        // evidence the cycle actually observed and never the sibling's claim.
        feed(
            &mut reasoner,
            vec![
                (1, strategy("earlier", &["ev-1"])),
                (2, evidence("ev-1")),
                (3, strategy("patch", &[])),
                (4, StructuredArtifact::Confidence { value: 0.8 }),
            ],
        );
        reasoner
            .observe(&event(5, ModelEventType::Completed, None))
            .expect("terminal");
        let outcome = reasoner.finish_cycle().expect("outcome");
        assert_eq!(outcome.artifact.selected_strategy, "patch");
        assert_eq!(
            outcome
                .artifact
                .selection_basis
                .iter()
                .filter(|basis| basis.kind == SelectionBasisKind::Evidence)
                .map(|basis| basis.reference.as_str())
                .collect::<Vec<_>>(),
            vec!["ev-1"],
            "the basis is the observed evidence, never a sibling strategy's citation"
        );
    }

    #[test]
    fn a_selection_with_neither_citation_nor_observed_evidence_is_refused() {
        let mut reasoner = CycleReasoner::new();
        reasoner.begin_cycle(&input());
        feed(
            &mut reasoner,
            vec![
                (1, strategy("patch", &[])),
                (2, StructuredArtifact::Confidence { value: 0.8 }),
            ],
        );
        reasoner
            .observe(&event(3, ModelEventType::Completed, None))
            .expect("terminal");
        assert_eq!(
            reasoner.finish_cycle(),
            Err(ReasoningError::InadmissibleSelectionBasis)
        );
    }

    #[test]
    fn an_unanchored_mutation_is_rejected_before_emission() {
        let mut reasoner = CycleReasoner::new();
        reasoner.begin_cycle(&input());
        let mutation = StructuredArtifact::Action {
            kind: ActionKind::Mutation,
            capability_id: "edit_file".to_owned(),
            arguments: vec![],
            target_frontier_item_id: Some("frontier-1".to_owned()),
            motivating_evidence_id: None,
            risk_class: None,
        };
        feed(
            &mut reasoner,
            vec![
                (1, strategy("edit", &["ev-1"])),
                (2, evidence("ev-1")),
                (3, StructuredArtifact::Confidence { value: 0.9 }),
                (4, mutation),
            ],
        );
        reasoner
            .observe(&event(5, ModelEventType::Completed, None))
            .expect("terminal");
        assert_eq!(
            reasoner.finish_cycle(),
            Err(ReasoningError::ProposalRejected(
                ProposalRejection::MissingMotivatingEvidence
            ))
        );
    }

    #[test]
    fn reasoning_text_is_never_retained() {
        let mut reasoner = CycleReasoner::new();
        reasoner.begin_cycle(&input());
        // A reasoning delta carries no artifact: the parser drops its content.
        let outcome = reasoner
            .observe(&event(1, ModelEventType::ReasoningDelta, None))
            .expect("discarded");
        assert_eq!(
            outcome,
            ModelEventOutcome::Discarded {
                event_type: ModelEventType::ReasoningDelta
            }
        );
        assert!(reasoner.artifacts().is_empty());
        assert!(!format!("{outcome:?}").contains("chain"));
    }

    #[test]
    fn a_completed_event_that_carries_content_still_terminates() {
        let mut reasoner = CycleReasoner::new();
        reasoner.begin_cycle(&input());
        feed(
            &mut reasoner,
            vec![
                (1, strategy("patch the parser", &["ev-1"])),
                (2, evidence("ev-1")),
                (3, StructuredArtifact::Confidence { value: 0.8 }),
            ],
        );
        // A `completed` event is terminal whatever it carries: content on the
        // last event must not leave the cycle waiting for another one.
        assert_eq!(
            reasoner.observe(&event(
                4,
                ModelEventType::Completed,
                Some(observation_action(false))
            )),
            Ok(ModelEventOutcome::Terminal)
        );
        let outcome = reasoner.finish_cycle().expect("outcome");
        assert!(outcome.artifact.next_action.is_some());
        assert!(outcome.proposal.is_some());
    }

    #[test]
    fn a_failed_event_is_an_error() {
        let mut reasoner = CycleReasoner::new();
        reasoner.begin_cycle(&input());
        let failed = ModelEvent {
            error: Some("provider rejected the request".to_owned()),
            ..event(1, ModelEventType::Failed, None)
        };
        assert!(matches!(
            reasoner.observe(&failed),
            Err(ReasoningError::ModelFailed { .. })
        ));
    }

    #[test]
    fn observing_before_beginning_is_an_error() {
        let mut reasoner = CycleReasoner::new();
        assert_eq!(
            reasoner.observe(&event(1, ModelEventType::Started, None)),
            Err(ReasoningError::CycleNotStarted)
        );
    }
}
