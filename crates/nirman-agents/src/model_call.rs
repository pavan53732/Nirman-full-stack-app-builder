//! `MODEL_CALL` construction (TA §3.5, §72.9).
//!
//! A worker never assembles context. It names the purpose of the request and
//! the context items it needs **by reference**; the supervisor's
//! `ContextOrchestrator` assembles the `ContextPackage` and `ModelGateway`
//! resolves the credential. Active hypotheses, rejected strategies, the effort
//! grant, and pending evidence triggers are constraint-class content and are
//! carried so the supervisor cannot evict them during compaction.

use crate::cycle::{
    ContextItemRef, CycleInput, EffortGrantRef, EvidenceTriggerRef, HypothesisRef, RejectedStrategy,
};

/// Why a model call is being made. Each value names a cycle stage of TA §71.4
/// and carries that stage's canonical token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelCallPurpose {
    /// Form hypotheses from the current observations.
    Hypothesize,
    /// Compare candidate strategies.
    Strategize,
    /// Select one strategy and state its basis.
    Select,
    /// Compare expected and observed outcomes.
    Reflect,
    /// Fold the reflection into the working state.
    Update,
    /// Decide how the cycle continues, repairs, replans, delegates,
    /// branches, or terminates.
    Decide,
}

impl ModelCallPurpose {
    /// The canonical cycle-stage token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hypothesize => "HYPOTHESIZE",
            Self::Strategize => "STRATEGIZE",
            Self::Select => "SELECT",
            Self::Reflect => "REFLECT",
            Self::Update => "UPDATE",
            Self::Decide => "DECIDE",
        }
    }

    /// The purpose a cycle stage's model call names, when the stage is one
    /// that asks the model for a structured artifact.
    ///
    /// The mapping is the cycle stage vocabulary itself (TA §71.4): no purpose
    /// exists that is not a stage, and no stage that reasons through the model
    /// lacks a purpose. Stages whose work is deterministic — the reducer's own
    /// edges, `AUTHORIZE`, `EXECUTE`, and `OBSERVE_RESULT` — name no purpose.
    pub fn for_stage(stage_token: &str) -> Option<Self> {
        match stage_token {
            "HYPOTHESIZE" => Some(Self::Hypothesize),
            "STRATEGIZE" => Some(Self::Strategize),
            "SELECT" => Some(Self::Select),
            "REFLECT" => Some(Self::Reflect),
            "UPDATE" => Some(Self::Update),
            "DECIDE" => Some(Self::Decide),
            _ => None,
        }
    }
}

/// A worker's request for one model call, with every context item by
/// reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelCall {
    /// The purpose of the request.
    pub purpose: ModelCallPurpose,
    /// Context items the request needs.
    pub context_items: Vec<ContextItemRef>,
    /// Active hypotheses (constraint-class content).
    pub hypotheses: Vec<HypothesisRef>,
    /// Rejected strategies (constraint-class content).
    pub rejected_strategies: Vec<RejectedStrategy>,
    /// The effort grant, when one was issued (constraint-class content).
    pub effort_grant: Option<EffortGrantRef>,
    /// Pending evidence triggers (constraint-class content).
    pub pending_evidence_triggers: Vec<EvidenceTriggerRef>,
}

impl ModelCall {
    /// Build a model call for an explicitly named purpose.
    ///
    /// The purpose is named by the caller and is never derived from which
    /// constraint-class lists happen to be empty, so a request for a
    /// reflection, an update, or a decision is emitted with that purpose
    /// whatever the cycle input happens to hold.
    pub fn for_purpose(purpose: ModelCallPurpose, input: &CycleInput) -> Self {
        Self {
            purpose,
            context_items: input.task_context.clone(),
            hypotheses: input.hypotheses.clone(),
            rejected_strategies: input.rejected_strategies.clone(),
            effort_grant: input.effort_grant.clone(),
            pending_evidence_triggers: input.pending_evidence_triggers.clone(),
        }
    }

    /// Every reference this call names, in one flat list.
    pub fn references(&self) -> Vec<String> {
        let mut references: Vec<String> = self
            .context_items
            .iter()
            .map(|item| item.reference().to_owned())
            .collect();
        references.extend(
            self.hypotheses
                .iter()
                .map(|hypothesis| hypothesis.hypothesis_id.clone()),
        );
        references.extend(
            self.rejected_strategies
                .iter()
                .map(|strategy| strategy.strategy.clone()),
        );
        if let Some(grant) = &self.effort_grant {
            references.push(grant.grant_id.clone());
        }
        references.extend(
            self.pending_evidence_triggers
                .iter()
                .map(|trigger| trigger.trigger_id.clone()),
        );
        references
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cycle::{
        ContextItemRef, EffortGrantRef, EffortLevel, EvidenceTriggerRef, HypothesisRef,
        RejectedStrategy,
    };

    fn input(hypotheses: Vec<HypothesisRef>, rejected: Vec<RejectedStrategy>) -> CycleInput {
        CycleInput {
            cycle_id: "cycle-1".to_owned(),
            task_id: "task-1".to_owned(),
            goal: "make the tests pass".to_owned(),
            task_context: vec![
                ContextItemRef::File {
                    path: "src/main.kt".to_owned(),
                },
                ContextItemRef::Symbol {
                    symbol_id: "sym-7".to_owned(),
                },
            ],
            prior_observations: vec![],
            hypotheses,
            rejected_strategies: rejected,
            pending_evidence_triggers: vec![EvidenceTriggerRef {
                trigger_id: "trigger-1".to_owned(),
            }],
            effort_grant: Some(EffortGrantRef {
                grant_id: "grant-1".to_owned(),
                effort_level: EffortLevel::Deep,
            }),
            active_constraints: vec![],
            locked_decisions: vec![],
            required_capabilities: vec![],
            worker_id: "worker-1".to_owned(),
            provider_id: "provider-1".to_owned(),
            input_revision: "rev-1".to_owned(),
        }
    }

    fn hypothesis() -> HypothesisRef {
        HypothesisRef {
            hypothesis_id: "h-1".to_owned(),
            statement: "the parser drops a field".to_owned(),
        }
    }

    fn rejected() -> RejectedStrategy {
        RejectedStrategy {
            strategy: "patch the parser".to_owned(),
            rejection_reason: "the field is not parsed at all".to_owned(),
            failure_signature_id: None,
        }
    }

    /// A call naming `purpose` keeps that purpose whatever the input lists
    /// hold: the purpose is emitted, never inferred from empty lists.
    fn named(purpose: ModelCallPurpose, input: &CycleInput) -> ModelCallPurpose {
        let call = ModelCall::for_purpose(purpose, input);
        assert_eq!(call.purpose, purpose);
        assert_eq!(call.purpose.as_str(), purpose.as_str());
        call.purpose
    }

    #[test]
    fn purpose_hypothesize_is_named_explicitly() {
        assert_eq!(
            named(ModelCallPurpose::Hypothesize, &input(vec![], vec![])),
            ModelCallPurpose::Hypothesize
        );
        // A fully populated input does not turn the named purpose into
        // another stage's.
        assert_eq!(
            named(
                ModelCallPurpose::Hypothesize,
                &input(vec![hypothesis()], vec![rejected()])
            ),
            ModelCallPurpose::Hypothesize
        );
        assert_eq!(ModelCallPurpose::Hypothesize.as_str(), "HYPOTHESIZE");
        assert_eq!(
            ModelCallPurpose::for_stage("HYPOTHESIZE"),
            Some(ModelCallPurpose::Hypothesize)
        );
    }

    #[test]
    fn purpose_strategize_is_named_explicitly() {
        assert_eq!(
            named(
                ModelCallPurpose::Strategize,
                &input(vec![hypothesis()], vec![])
            ),
            ModelCallPurpose::Strategize
        );
        assert_eq!(
            named(ModelCallPurpose::Strategize, &input(vec![], vec![])),
            ModelCallPurpose::Strategize
        );
        assert_eq!(ModelCallPurpose::Strategize.as_str(), "STRATEGIZE");
        assert_eq!(
            ModelCallPurpose::for_stage("STRATEGIZE"),
            Some(ModelCallPurpose::Strategize)
        );
    }

    #[test]
    fn purpose_select_is_named_explicitly() {
        assert_eq!(
            named(
                ModelCallPurpose::Select,
                &input(vec![hypothesis()], vec![rejected()])
            ),
            ModelCallPurpose::Select
        );
        assert_eq!(
            named(ModelCallPurpose::Select, &input(vec![], vec![])),
            ModelCallPurpose::Select
        );
        assert_eq!(ModelCallPurpose::Select.as_str(), "SELECT");
        assert_eq!(
            ModelCallPurpose::for_stage("SELECT"),
            Some(ModelCallPurpose::Select)
        );
    }

    #[test]
    fn purpose_reflect_is_named_explicitly() {
        // The empty-list inference this replaces could never emit REFLECT.
        assert_eq!(
            named(ModelCallPurpose::Reflect, &input(vec![], vec![])),
            ModelCallPurpose::Reflect
        );
        assert_eq!(ModelCallPurpose::Reflect.as_str(), "REFLECT");
        assert_eq!(
            ModelCallPurpose::for_stage("REFLECT"),
            Some(ModelCallPurpose::Reflect)
        );
    }

    #[test]
    fn purpose_update_is_named_explicitly() {
        assert_eq!(
            named(ModelCallPurpose::Update, &input(vec![], vec![])),
            ModelCallPurpose::Update
        );
        assert_eq!(ModelCallPurpose::Update.as_str(), "UPDATE");
        assert_eq!(
            ModelCallPurpose::for_stage("UPDATE"),
            Some(ModelCallPurpose::Update)
        );
    }

    #[test]
    fn purpose_decide_is_named_explicitly() {
        assert_eq!(
            named(
                ModelCallPurpose::Decide,
                &input(vec![hypothesis()], vec![rejected()])
            ),
            ModelCallPurpose::Decide
        );
        assert_eq!(ModelCallPurpose::Decide.as_str(), "DECIDE");
        assert_eq!(
            ModelCallPurpose::for_stage("DECIDE"),
            Some(ModelCallPurpose::Decide)
        );
    }

    #[test]
    fn only_the_reasoning_stages_of_the_cycle_name_a_purpose() {
        assert_eq!(ModelCallPurpose::for_stage("OBSERVE"), None);
        assert_eq!(ModelCallPurpose::for_stage("AUTHORIZE"), None);
        assert_eq!(ModelCallPurpose::for_stage("EXECUTE"), None);
        assert_eq!(ModelCallPurpose::for_stage("OBSERVE_RESULT"), None);
        // Every purpose is the token of the stage it names, and every one of
        // the thirteen canonical TA §71.4 stage tokens round-trips through it.
        const CANONICAL_STAGE_TOKENS: [&str; 13] = [
            "OBSERVE",
            "UNDERSTAND",
            "HYPOTHESIZE",
            "STRATEGIZE",
            "SELECT",
            "AUTHORIZE",
            "EXECUTE",
            "OBSERVE_RESULT",
            "REFLECT",
            "UPDATE",
            "DECIDE",
            "DELEGATE",
            "SPECULATE",
        ];
        for stage in CANONICAL_STAGE_TOKENS {
            if let Some(purpose) = ModelCallPurpose::for_stage(stage) {
                assert_eq!(purpose.as_str(), stage);
            }
        }
    }

    #[test]
    fn every_context_item_is_carried_by_reference_only() {
        let call = ModelCall::for_purpose(ModelCallPurpose::Hypothesize, &input(vec![], vec![]));
        assert_eq!(call.context_items.len(), 2);
        assert_eq!(call.context_items[0].kind(), "file");
        assert_eq!(call.context_items[0].reference(), "src/main.kt");
        // A reference carries an identity: there is no content field to fill.
        let debug = format!("{call:?}");
        assert!(!debug.contains("fn main"), "no source content is inlined");
    }

    #[test]
    fn constraint_class_content_is_never_dropped() {
        let hypothesis = HypothesisRef {
            hypothesis_id: "h-1".to_owned(),
            statement: "a statement".to_owned(),
        };
        let rejected = RejectedStrategy {
            strategy: "s-1".to_owned(),
            rejection_reason: "r-1".to_owned(),
            failure_signature_id: Some("fs-1".to_owned()),
        };
        let call = ModelCall::for_purpose(
            ModelCallPurpose::Select,
            &input(vec![hypothesis], vec![rejected]),
        );
        assert_eq!(call.hypotheses.len(), 1);
        assert_eq!(call.rejected_strategies.len(), 1);
        assert_eq!(
            call.effort_grant.as_ref().expect("grant").grant_id,
            "grant-1"
        );
        assert_eq!(call.pending_evidence_triggers.len(), 1);

        let references = call.references();
        for expected in ["src/main.kt", "sym-7", "h-1", "s-1", "grant-1", "trigger-1"] {
            assert!(references.contains(&expected.to_owned()), "{expected}");
        }
    }
}
