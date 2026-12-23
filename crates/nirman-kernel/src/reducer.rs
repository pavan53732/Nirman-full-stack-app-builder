//! `AgentLoopReducer`: the deterministic kernel step function (TA §58.2).
//!
//! The reducer folds one cycle signal into the next proposed cycle state and
//! records every accepted or rejected transition. It commits nothing and holds
//! no authority: it performs no ledger write, makes no policy decision, and
//! calls no provider. `LifecycleAuthority` (the `SessionReducer` of TA §45.1)
//! remains the only committer of a lifecycle transition.

use crate::cycle::{
    AuthorizeDecision, CycleBranch, CycleSignal, CycleStage, CycleState, CycleTransition,
    ReducerError, RejectedTransition,
};
use crate::progress::{CycleDecisionTrace, ProgressEvaluator};

/// The deterministic agent-loop step function.
///
/// Construct with [`AgentLoopReducer::new`], feed signals with
/// [`AgentLoopReducer::apply`], and read the proposed state with
/// [`AgentLoopReducer::state`]. The reducer is pure: it owns only its proposed
/// state and the transition records, never durable state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentLoopReducer {
    state: CycleState,
    history: Vec<CycleTransition>,
    rejections: Vec<RejectedTransition>,
    decisions: Vec<CycleDecisionTrace>,
}

impl AgentLoopReducer {
    /// Start a cycle at `OBSERVE`.
    pub fn new() -> Self {
        Self {
            state: CycleState::Stage(CycleStage::Observe),
            history: Vec::new(),
            rejections: Vec::new(),
            decisions: Vec::new(),
        }
    }

    /// The proposed cycle state after every accepted signal so far.
    pub fn state(&self) -> CycleState {
        self.state
    }

    /// The current stage, or `None` once the cycle has terminated.
    pub fn stage(&self) -> Option<CycleStage> {
        self.state.stage()
    }

    /// Every accepted transition, in order.
    pub fn history(&self) -> &[CycleTransition] {
        &self.history
    }

    /// Every rejected signal, in order.
    pub fn rejections(&self) -> &[RejectedTransition] {
        &self.rejections
    }

    /// Every `CycleDecisionTrace` recorded by a `DECIDE` selection, in order
    /// (BS §80.4.6; SCHEMAS §1.87).
    pub fn decision_traces(&self) -> &[CycleDecisionTrace] {
        &self.decisions
    }

    /// Whether the cycle has reached a terminal outcome.
    pub fn is_terminated(&self) -> bool {
        self.state.is_terminal()
    }

    /// Fold one signal into the next proposed state.
    ///
    /// Legal edges are exactly those of TA §71.4. An illegal signal, an
    /// unanchored mutation proposal at `AUTHORIZE`, or any signal after a
    /// terminal outcome is rejected with a typed error, recorded in
    /// [`AgentLoopReducer::rejections`], and leaves the state unchanged.
    pub fn apply(&mut self, signal: CycleSignal) -> Result<CycleTransition, ReducerError> {
        let from = self.state;
        let next = match from {
            CycleState::Terminal(outcome) => Err(ReducerError::Terminal { outcome }),
            CycleState::Stage(stage) => advance(stage, &signal),
        };

        match next {
            Ok((to, decision)) => {
                if let Some(trace) = decision {
                    self.decisions.push(trace);
                }
                let transition = CycleTransition { from, to, signal };
                self.state = to;
                self.history.push(transition.clone());
                Ok(transition)
            }
            Err(error) => {
                self.rejections.push(RejectedTransition {
                    from,
                    signal,
                    error: error.clone(),
                });
                Err(error)
            }
        }
    }
}

impl Default for AgentLoopReducer {
    fn default() -> Self {
        Self::new()
    }
}

/// The single transition function: TA §71.4's edges, nothing else.
///
/// Returns the next state and, for a `DECIDE` selection, the recorded
/// `CycleDecisionTrace`.
fn advance(
    stage: CycleStage,
    signal: &CycleSignal,
) -> Result<(CycleState, Option<CycleDecisionTrace>), ReducerError> {
    use CycleSignal as S;
    use CycleStage as Stage;

    // `DECIDE` does not accept a caller-supplied branch: `ProgressEvaluator`
    // selects it by the ordered criteria table of BS §80.4.6 (ADR-261) and
    // every selection is recorded.
    if let (Stage::Decide, S::Decided(request)) = (stage, signal) {
        let decision = ProgressEvaluator::new().decide(request);
        let state = match decision.branch {
            CycleBranch::Continue => CycleState::Stage(Stage::Observe),
            CycleBranch::Repair => CycleState::Stage(Stage::Hypothesize),
            CycleBranch::Replan => CycleState::Stage(Stage::Understand),
            CycleBranch::Delegate => CycleState::Stage(Stage::Delegate),
            CycleBranch::Branch => CycleState::Stage(Stage::Speculate),
            CycleBranch::Terminate(outcome) => CycleState::Terminal(outcome),
        };
        return Ok((state, Some(decision.trace)));
    }

    let next = match (stage, signal) {
        (Stage::Observe, S::Observed) => Stage::Understand,
        (Stage::Understand, S::Understood) => Stage::Hypothesize,
        (Stage::Hypothesize, S::Hypothesized) => Stage::Strategize,
        (Stage::Strategize, S::Strategized) => Stage::Select,
        (Stage::Select, S::Selected) => Stage::Authorize,
        (Stage::Authorize, S::Authorized(authorization)) => {
            // Frontier-first (TA §58.2; BS §52.3): a mutation proposal without
            // both frontier anchors is answered before any policy decision.
            if let Some(proposal) = &authorization.proposal
                && !proposal.is_frontier_anchored()
            {
                return Err(ReducerError::EvidenceNotAcquired {
                    target_frontier_item_id: proposal.target_frontier_item_id.clone(),
                    motivating_evidence_id: proposal.motivating_evidence_id.clone(),
                });
            }
            match authorization.decision {
                AuthorizeDecision::Granted => Stage::Execute,
                AuthorizeDecision::Denied => Stage::Strategize,
            }
        }
        (Stage::Execute, S::Executed) => Stage::ObserveResult,
        (Stage::ObserveResult, S::ResultObserved) => Stage::Reflect,
        (Stage::Reflect, S::Reflected) => Stage::Update,
        (Stage::Update, S::Updated) => Stage::Decide,
        (Stage::Delegate, S::Delegated) => Stage::Observe,
        (Stage::Speculate, S::Speculated) => Stage::Observe,
        _ => {
            return Err(ReducerError::IllegalTransition {
                from: CycleState::Stage(stage),
                signal: signal.clone(),
            });
        }
    };

    Ok((CycleState::Stage(next), None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cycle::{
        Authorization, AuthorizeDecision, CycleBranch, CycleOutcome, MutationProposal,
    };
    use crate::progress::{
        CycleDecisionInputs, CycleDecisionRequest, PlanImpact, PressureResponse, ReflectionOutcome,
        TrajectoryProposal, TrajectoryVerdict,
    };

    fn authorized(decision: AuthorizeDecision) -> CycleSignal {
        CycleSignal::Authorized(Authorization {
            decision,
            proposal: None,
        })
    }

    /// Neutral inputs that select row 20 (`continue`).
    fn decide_baseline() -> CycleDecisionInputs {
        CycleDecisionInputs {
            reflection_outcome: ReflectionOutcome::Success,
            reflection_plan_impact: PlanImpact::None,
            evidence_frontier_clear: false,
            evidence_frontier_hash: "frontier-hash".to_owned(),
            recovery_attempt_count: 0,
            recovery_attempt_policy: 3,
            recovery_level_applicable: 0,
            halt_or_cancel_requested: false,
            pending_directive_ids: Vec::new(),
            open_hypothesis_ids: Vec::new(),
            untested_discriminating_test_refs: Vec::new(),
            discriminating_test_available: false,
            cheaper_untested_test_available: false,
            trajectory_verdict: None,
            trajectory_proposal: None,
            trajectory_assessment_ref: None,
            trajectory_trigger_kind: None,
            premise_invalidation_requires_replan: false,
            premise_invalidation_ref: None,
            resource_pressure_response: PressureResponse::None,
            observed_pressure_cause: None,
            decision_node_ref: None,
            deliberation_resolves_escalation: false,
            passed_through_prior_repair_or_replan: false,
            independent_work_remains: true,
            every_remaining_requirement_blocked_or_user_required: false,
        }
    }

    fn decide_request(inputs: CycleDecisionInputs) -> CycleDecisionRequest {
        CycleDecisionRequest {
            trace_id: "trace-1".to_owned(),
            cycle_id: "cycle-1".to_owned(),
            task_id: "task-1".to_owned(),
            session_id: "session-1".to_owned(),
            decided_at_event_id: 1,
            recorded_at: "2026-12-16T00:00:00Z".to_owned(),
            inputs,
        }
    }

    /// Inputs whose criteria table row selects `target`.
    fn decide_inputs_for(target: CycleStage) -> CycleDecisionInputs {
        let mut input = decide_baseline();
        match target {
            // Row 20, otherwise.
            CycleStage::Observe => {}
            // Row 10, PARTIAL with planImpact none.
            CycleStage::Hypothesize => input.reflection_outcome = ReflectionOutcome::Partial,
            // Row 5, premise invalidation.
            CycleStage::Understand => input.premise_invalidation_requires_replan = true,
            // Row 18, escalate with level 6 resolved by deliberation.
            CycleStage::Delegate => {
                input.reflection_plan_impact = PlanImpact::Escalate;
                input.deliberation_resolves_escalation = true;
                input.recovery_level_applicable = 6;
            }
            // Row 6, trajectory drifted toward an alternative branch.
            CycleStage::Speculate => {
                input.trajectory_verdict = Some(TrajectoryVerdict::Drifted);
                input.trajectory_proposal = Some(TrajectoryProposal::BranchAlternative);
            }
            other => panic!("no DECIDE input selects {other}"),
        }
        input
    }

    /// Inputs whose criteria table row selects `outcome` as the terminal.
    fn decide_inputs_for_outcome(outcome: CycleOutcome) -> CycleDecisionInputs {
        let mut input = decide_baseline();
        match outcome {
            // Row 1, halt or cancellation.
            CycleOutcome::Blocked => input.halt_or_cancel_requested = true,
            // Row 2, no safe resource path.
            CycleOutcome::SafelyFailed => {
                input.resource_pressure_response = PressureResponse::BlockedNoSafePath;
            }
            // Row 3, unresolved DecisionNode.
            CycleOutcome::Waiting => input.decision_node_ref = Some("decision-1".to_owned()),
            // Row 9, recovered after a prior repair.
            CycleOutcome::Recovered => {
                input.evidence_frontier_clear = true;
                input.passed_through_prior_repair_or_replan = true;
            }
            // Row 4, unresolved escalation.
            CycleOutcome::Escalated => input.reflection_plan_impact = PlanImpact::Escalate,
            // Row 8, completed.
            CycleOutcome::Completed => input.evidence_frontier_clear = true,
        }
        input
    }

    fn decided(inputs: CycleDecisionInputs) -> CycleSignal {
        CycleSignal::Decided(Box::new(decide_request(inputs)))
    }

    fn signal_for(from: CycleStage, to: CycleStage) -> CycleSignal {
        use CycleStage as Stage;
        match (from, to) {
            (Stage::Observe, Stage::Understand) => CycleSignal::Observed,
            (Stage::Understand, Stage::Hypothesize) => CycleSignal::Understood,
            (Stage::Hypothesize, Stage::Strategize) => CycleSignal::Hypothesized,
            (Stage::Strategize, Stage::Select) => CycleSignal::Strategized,
            (Stage::Select, Stage::Authorize) => CycleSignal::Selected,
            (Stage::Authorize, Stage::Execute) => authorized(AuthorizeDecision::Granted),
            (Stage::Authorize, Stage::Strategize) => authorized(AuthorizeDecision::Denied),
            (Stage::Execute, Stage::ObserveResult) => CycleSignal::Executed,
            (Stage::ObserveResult, Stage::Reflect) => CycleSignal::ResultObserved,
            (Stage::Reflect, Stage::Update) => CycleSignal::Reflected,
            (Stage::Update, Stage::Decide) => CycleSignal::Updated,
            (Stage::Decide, to) => decided(decide_inputs_for(to)),
            (Stage::Delegate, Stage::Observe) => CycleSignal::Delegated,
            (Stage::Speculate, Stage::Observe) => CycleSignal::Speculated,
            (from, to) => panic!("no signal for non-edge {from} -> {to}"),
        }
    }

    /// Walk the canonical forward chain until the reducer sits at `target`,
    /// taking the `DECIDE` branch that leads toward it.
    fn reducer_at(target: CycleStage) -> AgentLoopReducer {
        let mut reducer = AgentLoopReducer::new();
        while reducer.stage() != Some(target) {
            let stage = reducer.stage().expect("walk stays in the cycle");
            let next = match stage {
                CycleStage::Decide => match target {
                    CycleStage::Delegate => CycleStage::Delegate,
                    CycleStage::Speculate => CycleStage::Speculate,
                    _ => CycleStage::Observe,
                },
                CycleStage::Delegate | CycleStage::Speculate => CycleStage::Observe,
                other => other.legal_targets()[0],
            };
            reducer
                .apply(signal_for(stage, next))
                .expect("canonical walk edge is legal");
        }
        reducer
    }

    #[test]
    fn starts_at_observe() {
        let reducer = AgentLoopReducer::new();
        assert_eq!(reducer.state(), CycleState::Stage(CycleStage::Observe));
        assert!(!reducer.is_terminated());
        assert!(reducer.history().is_empty());
        assert!(reducer.rejections().is_empty());
        assert!(reducer.decision_traces().is_empty());
        assert_eq!(AgentLoopReducer::default(), reducer);
    }

    #[test]
    fn decide_records_the_cycle_decision_trace() {
        let mut reducer = reducer_at(CycleStage::Decide);
        assert!(reducer.decision_traces().is_empty());
        reducer.apply(decided(decide_baseline())).unwrap();
        assert_eq!(reducer.decision_traces().len(), 1);
        let trace = &reducer.decision_traces()[0];
        assert_eq!(trace.first_matching_criterion, 20);
        assert_eq!(trace.selected_branch, CycleBranch::Continue);
        assert_eq!(
            trace.ordered_criteria_evaluated,
            (1..20).collect::<Vec<u8>>()
        );
    }

    #[test]
    fn terminal_decide_records_its_trace_before_ending() {
        let mut reducer = reducer_at(CycleStage::Decide);
        reducer
            .apply(decided(decide_inputs_for_outcome(CycleOutcome::Waiting)))
            .unwrap();
        assert!(reducer.is_terminated());
        assert_eq!(reducer.decision_traces().len(), 1);
        assert_eq!(
            reducer.decision_traces()[0].terminal_outcome,
            Some(CycleOutcome::Waiting)
        );
    }

    #[test]
    fn every_legal_stage_edge_is_accepted() {
        for from in CycleStage::ALL {
            for &to in from.legal_targets() {
                let mut reducer = reducer_at(from);
                let transition = reducer
                    .apply(signal_for(from, to))
                    .unwrap_or_else(|error| panic!("legal edge {from} -> {to} rejected: {error}"));
                assert_eq!(transition.from, CycleState::Stage(from));
                assert_eq!(transition.to, CycleState::Stage(to));
                assert_eq!(reducer.state(), CycleState::Stage(to));
            }
        }
    }

    #[test]
    fn representative_illegal_edges_are_rejected() {
        use CycleStage::*;
        let cases = [
            (Observe, CycleSignal::Executed),
            (Observe, decided(decide_baseline())),
            (Execute, decided(decide_baseline())),
            (Authorize, CycleSignal::Observed),
            (Update, CycleSignal::Observed),
            (Select, CycleSignal::Observed),
            (Decide, CycleSignal::Executed),
            (Delegate, CycleSignal::Speculated),
            (Speculate, CycleSignal::Delegated),
        ];
        for (stage, signal) in cases {
            let mut reducer = reducer_at(stage);
            let error = reducer
                .apply(signal.clone())
                .expect_err("edge must be rejected");
            assert!(
                matches!(error, ReducerError::IllegalTransition { from, .. } if from == CycleState::Stage(stage)),
                "unexpected error for {stage} + {signal:?}: {error}"
            );
            assert_eq!(
                reducer.state(),
                CycleState::Stage(stage),
                "state must not move"
            );
            assert_eq!(reducer.rejections().len(), 1);
            assert_eq!(reducer.rejections()[0].error, error);
        }
    }

    #[test]
    fn execute_is_reachable_only_from_granted_authorize() {
        for stage in CycleStage::ALL {
            assert_eq!(
                stage.legal_targets().contains(&CycleStage::Execute),
                stage == CycleStage::Authorize,
                "{stage} must not enter EXECUTE"
            );
        }
        let mut granted = reducer_at(CycleStage::Authorize);
        assert_eq!(
            granted
                .apply(authorized(AuthorizeDecision::Granted))
                .unwrap()
                .to,
            CycleState::Stage(CycleStage::Execute)
        );
    }

    #[test]
    fn denied_authorize_returns_to_strategize() {
        let mut reducer = reducer_at(CycleStage::Authorize);
        let transition = reducer
            .apply(authorized(AuthorizeDecision::Denied))
            .unwrap();
        assert_eq!(transition.to, CycleState::Stage(CycleStage::Strategize));
        assert_eq!(reducer.stage(), Some(CycleStage::Strategize));
        // The denial is recorded as a transition, not as a terminal state.
        assert!(!reducer.is_terminated());
    }

    #[test]
    fn frontier_first_rejects_unanchored_mutation_proposal() {
        let mut reducer = reducer_at(CycleStage::Authorize);
        let error = reducer
            .apply(CycleSignal::Authorized(Authorization::granted_mutation(
                MutationProposal::unanchored(),
            )))
            .expect_err("unanchored mutation must not be authorized");
        assert!(matches!(error, ReducerError::EvidenceNotAcquired { .. }));
        assert_eq!(reducer.stage(), Some(CycleStage::Authorize));
        assert_eq!(reducer.history().len(), 5);
        assert_eq!(reducer.rejections().len(), 1);

        // One anchor alone is still insufficient.
        let half = MutationProposal {
            target_frontier_item_id: Some("frontier-1".to_owned()),
            motivating_evidence_id: None,
        };
        let error = reducer
            .apply(CycleSignal::Authorized(Authorization::granted_mutation(
                half,
            )))
            .expect_err("half-anchored mutation must not be authorized");
        assert_eq!(
            error,
            ReducerError::EvidenceNotAcquired {
                target_frontier_item_id: Some("frontier-1".to_owned()),
                motivating_evidence_id: None,
            }
        );
    }

    #[test]
    fn frontier_anchored_mutation_proposal_is_authorized() {
        let mut reducer = reducer_at(CycleStage::Authorize);
        let proposal = MutationProposal::anchored("frontier-1", "evidence-1");
        let transition = reducer
            .apply(CycleSignal::Authorized(Authorization::granted_mutation(
                proposal,
            )))
            .unwrap();
        assert_eq!(transition.to, CycleState::Stage(CycleStage::Execute));
    }

    #[test]
    fn observation_proposal_needs_no_frontier_anchor() {
        let mut reducer = reducer_at(CycleStage::Authorize);
        let transition = reducer
            .apply(CycleSignal::Authorized(Authorization::granted_observation()))
            .unwrap();
        assert_eq!(transition.to, CycleState::Stage(CycleStage::Execute));
    }

    #[test]
    fn decide_routes_every_branch() {
        use CycleStage::*;
        let cases = [
            (CycleBranch::Continue, Observe),
            (CycleBranch::Repair, Hypothesize),
            (CycleBranch::Replan, Understand),
            (CycleBranch::Delegate, Delegate),
            (CycleBranch::Branch, Speculate),
        ];
        for (branch, target) in cases {
            let mut reducer = reducer_at(Decide);
            let transition = reducer.apply(decided(decide_inputs_for(target))).unwrap();
            assert_eq!(transition.to, CycleState::Stage(target), "branch {branch}");
        }
    }

    #[test]
    fn delegate_and_speculate_return_to_observe() {
        let mut delegated = reducer_at(CycleStage::Decide);
        delegated
            .apply(decided(decide_inputs_for(CycleStage::Delegate)))
            .unwrap();
        assert_eq!(delegated.stage(), Some(CycleStage::Delegate));
        let transition = delegated.apply(CycleSignal::Delegated).unwrap();
        assert_eq!(transition.to, CycleState::Stage(CycleStage::Observe));

        let mut speculated = reducer_at(CycleStage::Decide);
        speculated
            .apply(decided(decide_inputs_for(CycleStage::Speculate)))
            .unwrap();
        assert_eq!(speculated.stage(), Some(CycleStage::Speculate));
        let transition = speculated.apply(CycleSignal::Speculated).unwrap();
        assert_eq!(transition.to, CycleState::Stage(CycleStage::Observe));
    }

    #[test]
    fn every_terminal_outcome_ends_the_cycle() {
        for outcome in CycleOutcome::ALL {
            let mut reducer = reducer_at(CycleStage::Decide);
            let transition = reducer
                .apply(decided(decide_inputs_for_outcome(outcome)))
                .unwrap();
            assert_eq!(transition.to, CycleState::Terminal(outcome));
            assert_eq!(reducer.state(), CycleState::Terminal(outcome));
            assert!(reducer.is_terminated());
            assert_eq!(reducer.stage(), None);

            // Nothing is legal after a terminal outcome.
            let error = reducer
                .apply(CycleSignal::Observed)
                .expect_err("terminal cycle accepts no signal");
            assert_eq!(error, ReducerError::Terminal { outcome });
            assert_eq!(reducer.rejections().len(), 1);
        }
    }

    #[test]
    fn terminate_is_only_legal_from_decide() {
        for stage in CycleStage::ALL {
            if stage == CycleStage::Decide {
                continue;
            }
            let mut reducer = reducer_at(stage);
            let error = reducer
                .apply(decided(decide_inputs_for_outcome(CycleOutcome::Completed)))
                .expect_err("terminate is a DECIDE edge");
            assert!(matches!(error, ReducerError::IllegalTransition { .. }));
            assert!(!reducer.is_terminated());
        }
    }

    #[test]
    fn full_happy_path_records_every_transition() {
        let mut reducer = AgentLoopReducer::new();
        let path = [
            CycleStage::Observe,
            CycleStage::Understand,
            CycleStage::Hypothesize,
            CycleStage::Strategize,
            CycleStage::Select,
            CycleStage::Authorize,
            CycleStage::Execute,
            CycleStage::ObserveResult,
            CycleStage::Reflect,
            CycleStage::Update,
            CycleStage::Decide,
            CycleStage::Observe,
        ];
        for pair in path.windows(2) {
            reducer.apply(signal_for(pair[0], pair[1])).unwrap();
        }
        assert_eq!(reducer.history().len(), path.len() - 1);
        assert_eq!(
            reducer.history()[0].from,
            CycleState::Stage(CycleStage::Observe)
        );
        assert_eq!(
            reducer.history().last().unwrap().to,
            CycleState::Stage(CycleStage::Observe)
        );
        assert!(reducer.rejections().is_empty());
    }
}
