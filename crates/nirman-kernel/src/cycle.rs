//! The canonical agent reasoning cycle (TA §71.4, ADR-230).
//!
//! This module holds the thirteen fine-grained cycle stages, the six terminal
//! cycle outcomes, the `DECIDE` branch set, and the authorization input. The
//! state machine has exactly one authority: technical architecture §71.4. The
//! `EVALUATE_PROGRESS` branches of TA §58.2 are a coarse progress
//! classification, not cycle states, and are deliberately absent here.

use std::fmt;

use crate::progress::CycleDecisionRequest;

/// One of the thirteen fine-grained stages of the canonical agent cycle
/// (TA §71.4, ADR-230).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CycleStage {
    /// Gather the observation that starts the cycle.
    Observe,
    /// Interpret the observation against the goal and current state.
    Understand,
    /// Form candidate explanations for the observed situation.
    Hypothesize,
    /// Choose a strategy among the candidate approaches.
    Strategize,
    /// Select the concrete action to propose.
    Select,
    /// Submit the selected action for authorization.
    Authorize,
    /// Run the authorized action.
    Execute,
    /// Observe what the executed action actually produced.
    ObserveResult,
    /// Interpret the result against the expected observation.
    Reflect,
    /// Fold the reflection into the working state.
    Update,
    /// Decide how the cycle continues, repairs, replans, delegates,
    /// branches, or terminates.
    Decide,
    /// Hand the work to a delegated worker or sub-agent.
    Delegate,
    /// Open a speculative candidate branch.
    Speculate,
}

impl CycleStage {
    /// Every cycle stage, in the order TA §71.4 draws them.
    pub const ALL: [Self; 13] = [
        Self::Observe,
        Self::Understand,
        Self::Hypothesize,
        Self::Strategize,
        Self::Select,
        Self::Authorize,
        Self::Execute,
        Self::ObserveResult,
        Self::Reflect,
        Self::Update,
        Self::Decide,
        Self::Delegate,
        Self::Speculate,
    ];

    /// The canonical token, identical to the TA §71.4 spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observe => "OBSERVE",
            Self::Understand => "UNDERSTAND",
            Self::Hypothesize => "HYPOTHESIZE",
            Self::Strategize => "STRATEGIZE",
            Self::Select => "SELECT",
            Self::Authorize => "AUTHORIZE",
            Self::Execute => "EXECUTE",
            Self::ObserveResult => "OBSERVE_RESULT",
            Self::Reflect => "REFLECT",
            Self::Update => "UPDATE",
            Self::Decide => "DECIDE",
            Self::Delegate => "DELEGATE",
            Self::Speculate => "SPECULATE",
        }
    }

    /// Parse a canonical stage token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|stage| stage.as_str() == token)
    }

    /// The stage-level edges TA §71.4 permits out of this stage.
    ///
    /// `AUTHORIZE` lists both `EXECUTE` (granted) and `STRATEGIZE` (denied);
    /// `DECIDE` lists the five non-terminal branch targets. Terminal outcomes
    /// are not stages and are therefore absent.
    pub fn legal_targets(self) -> &'static [Self] {
        match self {
            Self::Observe => &[Self::Understand],
            Self::Understand => &[Self::Hypothesize],
            Self::Hypothesize => &[Self::Strategize],
            Self::Strategize => &[Self::Select],
            Self::Select => &[Self::Authorize],
            Self::Authorize => &[Self::Execute, Self::Strategize],
            Self::Execute => &[Self::ObserveResult],
            Self::ObserveResult => &[Self::Reflect],
            Self::Reflect => &[Self::Update],
            Self::Update => &[Self::Decide],
            Self::Decide => &[
                Self::Observe,
                Self::Hypothesize,
                Self::Understand,
                Self::Delegate,
                Self::Speculate,
            ],
            Self::Delegate | Self::Speculate => &[Self::Observe],
        }
    }

    /// Whether TA §71.4 draws the edge `self -> next` between stages.
    pub fn can_transition_to(self, next: Self) -> bool {
        self.legal_targets().contains(&next)
    }

    /// The coarse build spec §52.2 name this stage is recorded under in
    /// `LoopHeartbeat.stateEntered` (ADR-230).
    pub fn coarse(self) -> CoarseCycleState {
        CoarseCycleState::from_fine(self)
    }
}

impl fmt::Display for CycleStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The nine names of the coarse durable-projection vocabulary
/// (build spec §52.2; `LoopHeartbeat.stateEntered`, SCHEMAS §1.78; ADR-230).
///
/// This is a projection of the thirteen fine stages of [`CycleStage`], not a
/// second state machine. The projection is total and surjective: every fine
/// stage maps to exactly one coarse name ([`Self::from_fine`]) and every coarse
/// name has at least one fine preimage ([`Self::preimages`]). The fine machine
/// remains authoritative for transitions; the coarse name exists for the
/// supervisor's liveness scan.
///
/// The six terminal [`CycleOutcome`]s are neither fine nor coarse cycle
/// states, so [`CycleState::coarse`] is `None` once a cycle has terminated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CoarseCycleState {
    /// `OBSERVE` ← `OBSERVE`.
    Observe,
    /// `UNDERSTAND` ← `UNDERSTAND`, `HYPOTHESIZE`.
    Understand,
    /// `PLAN` ← `STRATEGIZE`, `SPECULATE`.
    Plan,
    /// `SELECT_ACTION` ← `SELECT`.
    SelectAction,
    /// `AUTHORIZE` ← `AUTHORIZE`.
    Authorize,
    /// `EXECUTE` ← `EXECUTE`.
    Execute,
    /// `OBSERVE_RESULT` ← `OBSERVE_RESULT`, `REFLECT`.
    ObserveResult,
    /// `UPDATE_STATE` ← `UPDATE`.
    UpdateState,
    /// `EVALUATE_PROGRESS` ← `DECIDE`, `DELEGATE`.
    EvaluateProgress,
}

impl CoarseCycleState {
    /// Every coarse state, in the order build spec §52.2 draws them.
    pub const ALL: [Self; 9] = [
        Self::Observe,
        Self::Understand,
        Self::Plan,
        Self::SelectAction,
        Self::Authorize,
        Self::Execute,
        Self::ObserveResult,
        Self::UpdateState,
        Self::EvaluateProgress,
    ];

    /// The canonical token, identical to the BS §52.2 spelling and to the
    /// `LoopHeartbeat.stateEntered` values of SCHEMAS §1.78.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observe => "OBSERVE",
            Self::Understand => "UNDERSTAND",
            Self::Plan => "PLAN",
            Self::SelectAction => "SELECT_ACTION",
            Self::Authorize => "AUTHORIZE",
            Self::Execute => "EXECUTE",
            Self::ObserveResult => "OBSERVE_RESULT",
            Self::UpdateState => "UPDATE_STATE",
            Self::EvaluateProgress => "EVALUATE_PROGRESS",
        }
    }

    /// Parse a canonical coarse token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == token)
    }

    /// The coarse name a fine stage projects onto (BS §52.2 table).
    pub fn from_fine(stage: CycleStage) -> Self {
        match stage {
            CycleStage::Observe => Self::Observe,
            CycleStage::Understand | CycleStage::Hypothesize => Self::Understand,
            CycleStage::Strategize | CycleStage::Speculate => Self::Plan,
            CycleStage::Select => Self::SelectAction,
            CycleStage::Authorize => Self::Authorize,
            CycleStage::Execute => Self::Execute,
            CycleStage::ObserveResult | CycleStage::Reflect => Self::ObserveResult,
            CycleStage::Update => Self::UpdateState,
            CycleStage::Decide | CycleStage::Delegate => Self::EvaluateProgress,
        }
    }

    /// The fine stages that project onto this coarse name (BS §52.2 table).
    ///
    /// The list is never empty: the projection is surjective.
    pub fn preimages(self) -> &'static [CycleStage] {
        match self {
            Self::Observe => &[CycleStage::Observe],
            Self::Understand => &[CycleStage::Understand, CycleStage::Hypothesize],
            Self::Plan => &[CycleStage::Strategize, CycleStage::Speculate],
            Self::SelectAction => &[CycleStage::Select],
            Self::Authorize => &[CycleStage::Authorize],
            Self::Execute => &[CycleStage::Execute],
            Self::ObserveResult => &[CycleStage::ObserveResult, CycleStage::Reflect],
            Self::UpdateState => &[CycleStage::Update],
            Self::EvaluateProgress => &[CycleStage::Decide, CycleStage::Delegate],
        }
    }
}

impl fmt::Display for CoarseCycleState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One of the six terminal cycle outcomes of TA §71.4.
///
/// These are kernel cycle outcomes, not cycle stages: `WAITING` and
/// `RECOVERED` end the cycle while the goal continues, and the other four can
/// end the goal as build spec §33.2 projects them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CycleOutcome {
    /// The goal is complete.
    Completed,
    /// Progress cannot continue without an external change.
    Blocked,
    /// The cycle waits for a user decision or an external event.
    Waiting,
    /// The cycle recovered and the goal continues in a later cycle.
    Recovered,
    /// The cycle stopped without progressing, with state preserved.
    SafelyFailed,
    /// The work needs a new user action or an explicit retry strategy.
    Escalated,
}

impl CycleOutcome {
    /// Every terminal cycle outcome, in TA §71.4 order.
    pub const ALL: [Self; 6] = [
        Self::Completed,
        Self::Blocked,
        Self::Waiting,
        Self::Recovered,
        Self::SafelyFailed,
        Self::Escalated,
    ];

    /// The canonical token, identical to the TA §71.4 spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "COMPLETED",
            Self::Blocked => "BLOCKED",
            Self::Waiting => "WAITING",
            Self::Recovered => "RECOVERED",
            Self::SafelyFailed => "SAFELY_FAILED",
            Self::Escalated => "ESCALATED",
        }
    }

    /// Parse a canonical terminal outcome token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|outcome| outcome.as_str() == token)
    }

    /// Whether this outcome also ends the goal rather than only the cycle.
    ///
    /// `WAITING` and `RECOVERED` end the cycle while the goal continues;
    /// `CycleDecisionTrace.terminatesGoal` records the distinction.
    pub fn terminates_goal(self) -> bool {
        !matches!(self, Self::Waiting | Self::Recovered)
    }
}

impl fmt::Display for CycleOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The `DECIDE` branch set of TA §71.4, matching
/// `CycleDecisionTrace.selectedBranch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CycleBranch {
    /// Run another cycle from `OBSERVE`.
    Continue,
    /// Repair the current approach from `HYPOTHESIZE`.
    Repair,
    /// Replan from `UNDERSTAND`.
    Replan,
    /// Delegate the work through `DELEGATE`.
    Delegate,
    /// Open a speculative branch through `SPECULATE`.
    Branch,
    /// End the cycle with a terminal outcome.
    Terminate(CycleOutcome),
}

impl CycleBranch {
    /// The canonical lower-case token of `CycleDecisionTrace.selectedBranch`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Continue => "continue",
            Self::Repair => "repair",
            Self::Replan => "replan",
            Self::Delegate => "delegate",
            Self::Branch => "branch",
            Self::Terminate(_) => "terminate",
        }
    }
}

impl fmt::Display for CycleBranch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Terminate(outcome) => write!(f, "terminate({outcome})"),
            other => f.write_str(other.as_str()),
        }
    }
}

/// The `AUTHORIZE` decision: the policy answer to the selected proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AuthorizeDecision {
    /// The proposal may execute.
    Granted,
    /// The proposal is denied; the cycle returns to `STRATEGIZE` with the
    /// denial recorded as an active constraint.
    Denied,
}

/// A mutation proposal's frontier anchors (TA §58.2; BS §52.3).
///
/// The field names mirror `AgentProposal.target_frontier_item_id` and
/// `AgentProposal.motivating_evidence_id`. A mutation proposal must carry both
/// before it can be authorized; otherwise the frontier-first rule answers
/// `EVIDENCE_NOT_ACQUIRED`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct MutationProposal {
    /// `AgentProposal.targetFrontierItemId`: the frontier item the mutation
    /// addresses.
    pub target_frontier_item_id: Option<String>,
    /// `AgentProposal.motivatingEvidenceId`: the acquired evidence that
    /// motivates the mutation.
    pub motivating_evidence_id: Option<String>,
}

impl MutationProposal {
    /// A proposal anchored to both frontier identities.
    pub fn anchored(
        target_frontier_item_id: impl Into<String>,
        motivating_evidence_id: impl Into<String>,
    ) -> Self {
        Self {
            target_frontier_item_id: Some(target_frontier_item_id.into()),
            motivating_evidence_id: Some(motivating_evidence_id.into()),
        }
    }

    /// A proposal with no frontier anchors.
    pub fn unanchored() -> Self {
        Self::default()
    }

    /// Whether both frontier anchors are present.
    pub fn is_frontier_anchored(&self) -> bool {
        self.target_frontier_item_id.is_some() && self.motivating_evidence_id.is_some()
    }
}

/// The input to the `AUTHORIZE` stage.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Authorization {
    /// The policy decision.
    pub decision: AuthorizeDecision,
    /// The proposal under decision. `None` is an observation proposal; a
    /// mutation proposal carries its frontier anchors.
    pub proposal: Option<MutationProposal>,
}

impl Authorization {
    /// A granted observation proposal.
    pub fn granted_observation() -> Self {
        Self {
            decision: AuthorizeDecision::Granted,
            proposal: None,
        }
    }

    /// A granted mutation proposal.
    pub fn granted_mutation(proposal: MutationProposal) -> Self {
        Self {
            decision: AuthorizeDecision::Granted,
            proposal: Some(proposal),
        }
    }

    /// A denied proposal.
    pub fn denied() -> Self {
        Self {
            decision: AuthorizeDecision::Denied,
            proposal: None,
        }
    }
}

/// The state of one agent cycle: either a stage or a terminal outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CycleState {
    /// The cycle is at a stage.
    Stage(CycleStage),
    /// The cycle has ended.
    Terminal(CycleOutcome),
}

impl CycleState {
    /// The stage, when the cycle has not terminated.
    pub fn stage(self) -> Option<CycleStage> {
        match self {
            Self::Stage(stage) => Some(stage),
            Self::Terminal(_) => None,
        }
    }

    /// The terminal outcome, when the cycle has ended.
    pub fn outcome(self) -> Option<CycleOutcome> {
        match self {
            Self::Stage(_) => None,
            Self::Terminal(outcome) => Some(outcome),
        }
    }

    /// Whether the cycle has ended.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Terminal(_))
    }

    /// The coarse BS §52.2 projection of this state, or `None` when the cycle
    /// has terminated: terminal outcomes are neither fine nor coarse cycle
    /// states (TA §71.4; ADR-230).
    pub fn coarse(self) -> Option<CoarseCycleState> {
        self.stage().map(CycleStage::coarse)
    }
}

impl fmt::Display for CycleState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stage(stage) => f.write_str(stage.as_str()),
            Self::Terminal(outcome) => f.write_str(outcome.as_str()),
        }
    }
}

/// One input to the reducer, named for the stage transition it requests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CycleSignal {
    /// `OBSERVE -> UNDERSTAND`.
    Observed,
    /// `UNDERSTAND -> HYPOTHESIZE`.
    Understood,
    /// `HYPOTHESIZE -> STRATEGIZE`.
    Hypothesized,
    /// `STRATEGIZE -> SELECT`.
    Strategized,
    /// `SELECT -> AUTHORIZE`.
    Selected,
    /// `AUTHORIZE -> EXECUTE` when granted, `AUTHORIZE -> STRATEGIZE` when
    /// denied.
    Authorized(Authorization),
    /// `EXECUTE -> OBSERVE_RESULT`.
    Executed,
    /// `OBSERVE_RESULT -> REFLECT`.
    ResultObserved,
    /// `REFLECT -> UPDATE`.
    Reflected,
    /// `UPDATE -> DECIDE`.
    Updated,
    /// The `DECIDE` branch selection. The `ProgressEvaluator` selects the
    /// branch from the request's durable inputs by the ordered criteria table
    /// of BS §80.4.6 (ADR-261); the request never carries a preselected
    /// branch.
    Decided(Box<CycleDecisionRequest>),
    /// `DELEGATE -> OBSERVE`.
    Delegated,
    /// `SPECULATE -> OBSERVE`.
    Speculated,
}

/// One accepted transition, recorded by the reducer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleTransition {
    /// The state the transition left.
    pub from: CycleState,
    /// The state the transition entered.
    pub to: CycleState,
    /// The signal that requested it.
    pub signal: CycleSignal,
}

impl CycleTransition {
    /// The coarse BS §52.2 name recorded in `LoopHeartbeat.stateEntered` for
    /// the state this transition entered, or `None` for a terminal transition
    /// (terminals are neither fine nor coarse cycle states).
    pub fn state_entered(&self) -> Option<CoarseCycleState> {
        self.to.coarse()
    }
}

/// One rejected transition, recorded by the reducer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedTransition {
    /// The state the rejected signal arrived in.
    pub from: CycleState,
    /// The rejected signal.
    pub signal: CycleSignal,
    /// Why it was rejected.
    pub error: ReducerError,
}

/// A typed rejection from the reducer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReducerError {
    /// The signal does not name an edge out of the current stage.
    IllegalTransition {
        /// The state the signal arrived in.
        from: CycleState,
        /// The rejected signal.
        signal: CycleSignal,
    },
    /// A mutation proposal reached `AUTHORIZE` without both frontier
    /// anchors, so the frontier-first rule answered `EVIDENCE_NOT_ACQUIRED`
    /// before any policy decision.
    EvidenceNotAcquired {
        /// The missing or present `targetFrontierItemId`.
        target_frontier_item_id: Option<String>,
        /// The missing or present `motivatingEvidenceId`.
        motivating_evidence_id: Option<String>,
    },
    /// The cycle already ended with this outcome.
    Terminal {
        /// The terminal outcome already reached.
        outcome: CycleOutcome,
    },
}

impl fmt::Display for ReducerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IllegalTransition { from, signal } => {
                write!(f, "illegal cycle transition from {from}: {signal:?}")
            }
            Self::EvidenceNotAcquired { .. } => f.write_str("EVIDENCE_NOT_ACQUIRED"),
            Self::Terminal { outcome } => write!(f, "cycle already terminated: {outcome}"),
        }
    }
}

impl std::error::Error for ReducerError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_are_closed_and_round_trip() {
        assert_eq!(CycleStage::ALL.len(), 13);
        let mut seen = Vec::new();
        for stage in CycleStage::ALL {
            assert_eq!(CycleStage::parse(stage.as_str()), Some(stage));
            assert_eq!(stage.to_string(), stage.as_str());
            assert!(!seen.contains(&stage), "duplicate stage {stage}");
            seen.push(stage);
        }
    }

    #[test]
    fn evaluate_progress_is_not_a_cycle_stage() {
        // TA §58.2: the coarse EVALUATE_PROGRESS branches are a progress
        // classification, not cycle states.
        for token in [
            "EVALUATE_PROGRESS",
            "CONTINUE",
            "RECOVER",
            "REPLAN",
            "COMPLETE",
            "PLAN",
            "SELECT_ACTION",
            "UPDATE_STATE",
        ] {
            assert_eq!(
                CycleStage::parse(token),
                None,
                "{token} must not be a stage"
            );
        }
    }

    #[test]
    fn outcomes_are_closed_and_round_trip() {
        assert_eq!(CycleOutcome::ALL.len(), 6);
        for outcome in CycleOutcome::ALL {
            assert_eq!(CycleOutcome::parse(outcome.as_str()), Some(outcome));
            assert_eq!(outcome.to_string(), outcome.as_str());
        }
        assert_eq!(CycleOutcome::parse("CANCELLED"), None);
        assert!(!CycleOutcome::Waiting.terminates_goal());
        assert!(!CycleOutcome::Recovered.terminates_goal());
        assert!(CycleOutcome::Completed.terminates_goal());
        assert!(CycleOutcome::Escalated.terminates_goal());
    }

    #[test]
    fn legal_edge_table_is_exactly_ta_71_4() {
        use CycleStage::*;
        let expected: &[(CycleStage, CycleStage)] = &[
            (Observe, Understand),
            (Understand, Hypothesize),
            (Hypothesize, Strategize),
            (Strategize, Select),
            (Select, Authorize),
            (Authorize, Execute),
            (Authorize, Strategize),
            (Execute, ObserveResult),
            (ObserveResult, Reflect),
            (Reflect, Update),
            (Update, Decide),
            (Decide, Observe),
            (Decide, Hypothesize),
            (Decide, Understand),
            (Decide, Delegate),
            (Decide, Speculate),
            (Delegate, Observe),
            (Speculate, Observe),
        ];
        for from in CycleStage::ALL {
            for to in CycleStage::ALL {
                let want = expected.contains(&(from, to));
                assert_eq!(
                    from.can_transition_to(to),
                    want,
                    "edge {from} -> {to} should be {want}"
                );
            }
        }
    }

    #[test]
    fn coarse_projection_is_exactly_bs_52_2() {
        use CycleStage as Fine;
        let expected: &[(CoarseCycleState, Fine)] = &[
            (CoarseCycleState::Observe, Fine::Observe),
            (CoarseCycleState::Understand, Fine::Understand),
            (CoarseCycleState::Understand, Fine::Hypothesize),
            (CoarseCycleState::Plan, Fine::Strategize),
            (CoarseCycleState::Plan, Fine::Speculate),
            (CoarseCycleState::SelectAction, Fine::Select),
            (CoarseCycleState::Authorize, Fine::Authorize),
            (CoarseCycleState::Execute, Fine::Execute),
            (CoarseCycleState::ObserveResult, Fine::ObserveResult),
            (CoarseCycleState::ObserveResult, Fine::Reflect),
            (CoarseCycleState::UpdateState, Fine::Update),
            (CoarseCycleState::EvaluateProgress, Fine::Decide),
            (CoarseCycleState::EvaluateProgress, Fine::Delegate),
        ];
        assert_eq!(expected.len(), CycleStage::ALL.len());
        for coarse in CoarseCycleState::ALL {
            for stage in CycleStage::ALL {
                let want = expected.contains(&(coarse, stage));
                assert_eq!(
                    stage.coarse() == coarse,
                    want,
                    "{stage} should project onto {coarse}: {want}"
                );
            }
        }
    }

    #[test]
    fn coarse_projection_is_total_and_surjective() {
        // Total: every fine stage maps to exactly one coarse state.
        for stage in CycleStage::ALL {
            assert!(CoarseCycleState::ALL.contains(&stage.coarse()));
        }
        // Surjective: every coarse state has at least one fine preimage, and
        // the preimage list is exactly the set of stages projecting onto it.
        let mut covered = 0;
        for coarse in CoarseCycleState::ALL {
            let preimages = coarse.preimages();
            assert!(!preimages.is_empty(), "{coarse} has no preimage");
            for &stage in preimages {
                assert_eq!(stage.coarse(), coarse);
            }
            covered += preimages.len();
        }
        assert_eq!(covered, CycleStage::ALL.len(), "projection is a partition");
    }

    #[test]
    fn coarse_tokens_are_the_state_entered_vocabulary() {
        assert_eq!(CoarseCycleState::ALL.len(), 9);
        for coarse in CoarseCycleState::ALL {
            assert_eq!(CoarseCycleState::parse(coarse.as_str()), Some(coarse));
            assert_eq!(coarse.to_string(), coarse.as_str());
        }
        assert_eq!(CoarseCycleState::parse("VALIDATE"), None);
        assert_eq!(CoarseCycleState::parse("HYPOTHESIZE"), None);
    }

    #[test]
    fn terminal_outcomes_have_no_coarse_projection() {
        for outcome in CycleOutcome::ALL {
            assert_eq!(CycleState::Terminal(outcome).coarse(), None);
        }
        for stage in CycleStage::ALL {
            assert_eq!(
                CycleState::Stage(stage).coarse(),
                Some(stage.coarse()),
                "{stage} must be recordable"
            );
        }
    }

    #[test]
    fn branch_tokens_match_cycle_decision_trace() {
        assert_eq!(CycleBranch::Continue.as_str(), "continue");
        assert_eq!(CycleBranch::Repair.as_str(), "repair");
        assert_eq!(CycleBranch::Replan.as_str(), "replan");
        assert_eq!(CycleBranch::Delegate.as_str(), "delegate");
        assert_eq!(CycleBranch::Branch.as_str(), "branch");
        assert_eq!(
            CycleBranch::Terminate(CycleOutcome::Blocked).to_string(),
            "terminate(BLOCKED)"
        );
    }

    #[test]
    fn mutation_proposal_requires_both_anchors() {
        assert!(!MutationProposal::unanchored().is_frontier_anchored());
        let one = MutationProposal {
            target_frontier_item_id: Some("frontier-1".to_owned()),
            motivating_evidence_id: None,
        };
        assert!(!one.is_frontier_anchored());
        assert!(MutationProposal::anchored("frontier-1", "evidence-1").is_frontier_anchored());
    }

    #[test]
    fn cycle_state_projects_stage_or_outcome() {
        let stage = CycleState::Stage(CycleStage::Reflect);
        assert_eq!(stage.stage(), Some(CycleStage::Reflect));
        assert_eq!(stage.outcome(), None);
        assert!(!stage.is_terminal());

        let terminal = CycleState::Terminal(CycleOutcome::Waiting);
        assert_eq!(terminal.stage(), None);
        assert_eq!(terminal.outcome(), Some(CycleOutcome::Waiting));
        assert!(terminal.is_terminal());
        assert_eq!(terminal.to_string(), "WAITING");
    }
}
