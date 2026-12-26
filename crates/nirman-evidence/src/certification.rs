//! `CertificationDecision` and `CompletionDecision`: the last two links of the
//! evidence chain (build spec §5.7.4, technical architecture §84.1–§84.2).
//!
//! The chain is `Observation → EvidenceRecord → ValidationResult →
//! CertificationDecision → CompletionDecision`. A certification decision is
//! evaluated over the ten-stage build-gate matrix of TA §84.1, from the
//! canonical [`BuildGateRecord`] rows of `nirman-schemas.md` §2.112; a partial
//! matrix is never certified. A completion decision is produced only when the
//! validation result is evidence-supported and the certification is certified,
//! and it refuses outright when no evidence id is bound — matching the ledger
//! rule that an evidence-free completion is never committed.
//!
//! TA §84.2 binds both to a revision: a gate recorded against a different
//! revision than the decision is evaluated at does not certify, because the
//! observation it carries is about other source. That rule is enforced here
//! rather than left to each caller.
//!
//! Like `ValidationResult`, these records are prose-defined at TA §84.2 and
//! carry no projected field block; the Rust fields are an implementation
//! representation, not a second canonical schema.

use std::collections::BTreeSet;

use nirman_domain::completion::CompletionState;
use nirman_domain::ids::{EvidenceId, TaskId};

use crate::gate::{BuildGateRecord, GateStage};
use crate::graph::EvidenceGraph;
use crate::validation::{ValidationOutcome, ValidationResult};

/// The ten build-gate stage tokens of TA §84.1, in matrix order.
///
/// Re-exported from [`GateStage`] so the matrix has exactly one definition.
pub const BUILD_GATE_STAGES: [&str; 10] = crate::gate::GATE_STAGES;

/// The outcome vocabulary of a certification decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertificationOutcome {
    /// Every stage of the matrix is `VERIFIED` with bound evidence at the
    /// decision's revision.
    Certified,
    /// At least one stage is missing, not verified, or recorded at another
    /// revision.
    NotCertified,
}

impl CertificationOutcome {
    /// The stable token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Certified => "CERTIFIED",
            Self::NotCertified => "NOT_CERTIFIED",
        }
    }
}

impl std::fmt::Display for CertificationOutcome {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One certification decision over the build-gate matrix of one task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificationDecision {
    /// Stable decision identity.
    pub decision_id: String,
    /// The task the decision is about.
    pub task_id: TaskId,
    /// The project revision the decision is evaluated at.
    pub project_revision: String,
    /// Every gate record the decision was evaluated over.
    pub gates: Vec<BuildGateRecord>,
    /// The decision outcome.
    pub outcome: CertificationOutcome,
    /// Why the decision is not certified; empty when certified.
    pub blocking_reasons: Vec<String>,
    /// Every evidence id bound by the gates, in stage order, deduplicated.
    pub evidence_ids: Vec<EvidenceId>,
    /// When the decision was recorded, in milliseconds since the Unix epoch.
    pub recorded_at_ms: u64,
}

impl CertificationDecision {
    /// Evaluate the build-gate matrix for one task.
    ///
    /// A stage is satisfied only by a `VERIFIED` gate that cites at least one
    /// evidence record and was recorded at this decision's revision. A missing
    /// stage, a non-`VERIFIED` result, a `VERIFIED` gate without evidence, or a
    /// gate from another revision blocks certification: a partial or
    /// mixed-revision matrix is never promoted to `CERTIFIED`.
    ///
    /// When a stage carries more than one record the latest one by
    /// `recorded_at` is the one evaluated, because a re-run supersedes the
    /// earlier attempt at the same stage.
    pub fn evaluate(
        decision_id: impl Into<String>,
        task_id: TaskId,
        project_revision: impl Into<String>,
        gates: Vec<BuildGateRecord>,
        recorded_at_ms: u64,
    ) -> Self {
        let project_revision = project_revision.into();
        let mut blocking_reasons = Vec::new();
        let mut evidence_ids: Vec<EvidenceId> = Vec::new();
        for stage in GateStage::ALL {
            let latest = gates
                .iter()
                .filter(|gate| gate.stage == stage)
                .max_by_key(|gate| gate.recorded_at);
            let Some(gate) = latest else {
                blocking_reasons.push(format!("the {stage} gate is missing"));
                continue;
            };
            if gate.revision != project_revision {
                blocking_reasons.push(format!(
                    "the {stage} gate was recorded at revision '{}', not '{project_revision}'",
                    gate.revision
                ));
                continue;
            }
            if gate.result != ValidationOutcome::Verified {
                blocking_reasons.push(format!("the {stage} gate is {}, not VERIFIED", gate.result));
                continue;
            }
            if gate.evidence_ids.is_empty() {
                blocking_reasons.push(format!("the {stage} gate is VERIFIED without evidence"));
                continue;
            }
            for evidence_id in &gate.evidence_ids {
                if !evidence_ids.contains(evidence_id) {
                    evidence_ids.push(evidence_id.clone());
                }
            }
        }
        let outcome = if blocking_reasons.is_empty() {
            CertificationOutcome::Certified
        } else {
            CertificationOutcome::NotCertified
        };
        Self {
            decision_id: decision_id.into(),
            task_id,
            project_revision,
            gates,
            outcome,
            blocking_reasons,
            evidence_ids,
            recorded_at_ms,
        }
    }

    /// Whether the decision certifies the task's evidence.
    pub fn is_certified(&self) -> bool {
        self.outcome == CertificationOutcome::Certified
    }
}

/// Why a completion decision was not produced as `COMPLETED`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionEvaluationRefusal {
    /// The decision cites no evidence record at all.
    NoEvidence,
    /// The validation result and certification decision are about different tasks.
    TaskMismatch {
        /// The task the validation result names.
        validation_task: TaskId,
        /// The task the certification names.
        certification_task: TaskId,
    },
}

impl std::fmt::Display for CompletionEvaluationRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoEvidence => formatter.write_str("the completion decision cites no evidence id"),
            Self::TaskMismatch {
                validation_task,
                certification_task,
            } => write!(
                formatter,
                "the validation result names task '{validation_task}' but the certification names task '{certification_task}'"
            ),
        }
    }
}

/// One completion decision produced by the completion evaluator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionDecision {
    /// Stable decision identity.
    pub decision_id: String,
    /// The task the decision is about.
    pub task_id: TaskId,
    /// The completion state of BS §5.7.2.
    pub state: CompletionState,
    /// The evidence ids the decision is bound to.
    pub evidence_ids: Vec<EvidenceId>,
    /// Every reason the state is not `COMPLETED`; empty when completed.
    pub blocking_reasons: Vec<String>,
    /// When the decision was recorded, in milliseconds since the Unix epoch.
    pub recorded_at_ms: u64,
}

impl CompletionDecision {
    /// Evaluate completion from a validation result and a certification
    /// decision against the evidence graph at `now_ms`.
    ///
    /// Returns `Err(CompletionEvaluationRefusal::NoEvidence)` when no evidence id is
    /// bound — the same rule the ledger enforces for the completion transition.
    /// `COMPLETED` is produced only when the validation is supported, the
    /// certification is certified, and the two name the same task.
    pub fn evaluate(
        decision_id: impl Into<String>,
        task_id: TaskId,
        validation: &ValidationResult,
        certification: &CertificationDecision,
        graph: &EvidenceGraph,
        now_ms: u64,
    ) -> Result<Self, CompletionEvaluationRefusal> {
        if validation.task_id != task_id || certification.task_id != task_id {
            return Err(CompletionEvaluationRefusal::TaskMismatch {
                validation_task: validation.task_id.clone(),
                certification_task: certification.task_id.clone(),
            });
        }
        let mut evidence_ids: Vec<EvidenceId> = Vec::new();
        for evidence_id in validation
            .evidence_ids
            .iter()
            .chain(certification.evidence_ids.iter())
        {
            if !evidence_ids.contains(evidence_id) {
                evidence_ids.push(evidence_id.clone());
            }
        }
        if validation.evidence_ids.is_empty() || evidence_ids.is_empty() {
            return Err(CompletionEvaluationRefusal::NoEvidence);
        }

        let mut blocking_reasons = Vec::new();
        let support = validation.support_at(graph, now_ms);
        if !support.is_supported() {
            let detail = support
                .refusals
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ");
            blocking_reasons.push(format!("validation unsupported: {detail}"));
        }
        if !certification.is_certified() {
            blocking_reasons.push(format!(
                "certification not certified: {}",
                certification.blocking_reasons.join("; ")
            ));
        }

        let state = if blocking_reasons.is_empty() {
            CompletionState::Completed
        } else {
            CompletionState::NotComplete
        };
        Ok(Self {
            decision_id: decision_id.into(),
            task_id,
            state,
            evidence_ids,
            blocking_reasons,
            recorded_at_ms: now_ms,
        })
    }

    /// Whether the decision marks the task complete.
    pub fn is_completed(&self) -> bool {
        self.state == CompletionState::Completed
    }

    /// The set of evidence ids bound to this decision.
    pub fn bound_evidence(&self) -> BTreeSet<&str> {
        self.evidence_ids.iter().map(EvidenceId::as_str).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{
        CommandOrSource, EvidenceCaptureContext, EvidenceRecord, EvidenceResult, EvidenceType,
    };
    use crate::validation::ValidationResult;

    const REVISION: &str = "rev-1";

    fn gate(stage: GateStage, outcome: ValidationOutcome, evidence: &[&str]) -> BuildGateRecord {
        BuildGateRecord {
            gate_id: format!("gate-{}", stage.as_str()),
            stage,
            platform: "windows".to_owned(),
            environment_id: "env-1".to_owned(),
            revision: REVISION.to_owned(),
            command_or_operation_ref: format!("operation:{}", stage.as_str()),
            evidence_ids: evidence.iter().map(|id| EvidenceId::new(*id)).collect(),
            result: outcome,
            recorded_at: 1_000,
        }
    }

    fn full_matrix() -> Vec<BuildGateRecord> {
        GateStage::ALL
            .into_iter()
            .map(|stage| gate(stage, ValidationOutcome::Verified, &["evidence-1"]))
            .collect()
    }

    fn graph_with_evidence(evidence_id: &str) -> EvidenceGraph {
        let record = EvidenceRecord::from_observation(
            EvidenceId::new(evidence_id),
            TaskId::new("task-1"),
            "node-1",
            EvidenceType::CommandResult,
            CommandOrSource::command("adb install"),
            EvidenceResult::Passed,
            EvidenceCaptureContext::new(
                "event-1",
                "operation-1",
                "session-1",
                "rev-1",
                "policy-1",
                "inputs-1",
            ),
        )
        .expect("valid observation");
        let mut graph = EvidenceGraph::new();
        graph
            .insert_with_provenance(record, crate::record::EvidenceProvenance::Observed)
            .expect("insert");
        graph
    }

    fn supported_validation() -> ValidationResult {
        let mut validation = ValidationResult::new(
            TaskId::new("task-1"),
            "node-1",
            "check-1",
            "rev-1",
            ValidationOutcome::Verified,
            vec![EvidenceId::new("evidence-1")],
        );
        validation.recorded_at_ms = 1_000;
        validation
    }

    #[test]
    fn a_full_verified_matrix_is_certified() {
        let decision = CertificationDecision::evaluate(
            "cert-1",
            TaskId::new("task-1"),
            REVISION,
            full_matrix(),
            2_000,
        );
        assert_eq!(decision.outcome, CertificationOutcome::Certified);
        assert!(decision.blocking_reasons.is_empty());
        assert_eq!(decision.evidence_ids, vec![EvidenceId::new("evidence-1")]);
    }

    #[test]
    fn a_partial_matrix_is_never_certified() {
        let mut gates = full_matrix();
        gates.retain(|gate| gate.stage != GateStage::RuntimeValidation);
        let decision = CertificationDecision::evaluate(
            "cert-2",
            TaskId::new("task-1"),
            REVISION,
            gates,
            2_000,
        );
        assert_eq!(decision.outcome, CertificationOutcome::NotCertified);
        assert!(
            decision
                .blocking_reasons
                .iter()
                .any(|reason| reason.contains("runtime_validation"))
        );
    }

    #[test]
    fn a_verified_gate_without_evidence_blocks_certification() {
        let mut gates = full_matrix();
        gates[0] = gate(GateStage::Compile, ValidationOutcome::Verified, &[]);
        let decision = CertificationDecision::evaluate(
            "cert-3",
            TaskId::new("task-1"),
            REVISION,
            gates,
            2_000,
        );
        assert_eq!(decision.outcome, CertificationOutcome::NotCertified);
        assert!(
            decision
                .blocking_reasons
                .iter()
                .any(|reason| reason.contains("VERIFIED without evidence"))
        );
    }

    #[test]
    fn a_non_verified_status_blocks_certification() {
        let mut gates = full_matrix();
        gates[5] = gate(
            GateStage::Launch,
            ValidationOutcome::Failed,
            &["evidence-1"],
        );
        let decision = CertificationDecision::evaluate(
            "cert-4",
            TaskId::new("task-1"),
            REVISION,
            gates,
            2_000,
        );
        assert_eq!(decision.outcome, CertificationOutcome::NotCertified);
        assert!(
            decision
                .blocking_reasons
                .iter()
                .any(|reason| reason.contains("launch gate is FAILED"))
        );
    }

    #[test]
    fn a_gate_from_another_revision_blocks_certification() {
        // TA §84.2: a gate is revision-bound, so a matrix assembled from
        // observations of other source never certifies this revision.
        let mut gates = full_matrix();
        gates[2].revision = "rev-0".to_owned();
        let decision = CertificationDecision::evaluate(
            "cert-rev",
            TaskId::new("task-1"),
            REVISION,
            gates,
            2_000,
        );
        assert_eq!(decision.outcome, CertificationOutcome::NotCertified);
        assert!(
            decision
                .blocking_reasons
                .iter()
                .any(|reason| reason.contains("rev-0"))
        );
    }

    #[test]
    fn the_latest_record_for_a_stage_is_the_one_evaluated() {
        let mut gates = full_matrix();
        // A failed earlier attempt that a later pass superseded must not block.
        let mut earlier = gate(
            GateStage::Bundle,
            ValidationOutcome::Failed,
            &["evidence-1"],
        );
        earlier.recorded_at = 10;
        gates.push(earlier);
        let decision = CertificationDecision::evaluate(
            "cert-late",
            TaskId::new("task-1"),
            REVISION,
            gates,
            2_000,
        );
        assert_eq!(decision.outcome, CertificationOutcome::Certified);
    }

    #[test]
    fn completion_without_evidence_is_refused() {
        let graph = EvidenceGraph::new();
        let mut validation = supported_validation();
        validation.evidence_ids.clear();
        let certification = CertificationDecision::evaluate(
            "cert-5",
            TaskId::new("task-1"),
            REVISION,
            full_matrix(),
            2_000,
        );
        let error = CompletionDecision::evaluate(
            "done-1",
            TaskId::new("task-1"),
            &validation,
            &certification,
            &graph,
            3_000,
        )
        .expect_err("no evidence is refused");
        assert_eq!(error, CompletionEvaluationRefusal::NoEvidence);
    }

    #[test]
    fn completion_requires_supported_validation_and_certification() {
        let graph = graph_with_evidence("evidence-1");
        let validation = supported_validation();
        let mut gates = full_matrix();
        gates[0] = gate(
            GateStage::Compile,
            ValidationOutcome::Unverified,
            &["evidence-1"],
        );
        let certification = CertificationDecision::evaluate(
            "cert-6",
            TaskId::new("task-1"),
            REVISION,
            gates,
            2_000,
        );
        let decision = CompletionDecision::evaluate(
            "done-2",
            TaskId::new("task-1"),
            &validation,
            &certification,
            &graph,
            3_000,
        )
        .expect("a decision is produced");
        assert_eq!(decision.state, CompletionState::NotComplete);
        assert!(
            decision
                .blocking_reasons
                .iter()
                .any(|reason| reason.contains("certification not certified"))
        );
    }

    #[test]
    fn completion_is_produced_only_when_both_links_hold() {
        let graph = graph_with_evidence("evidence-1");
        let validation = supported_validation();
        let certification = CertificationDecision::evaluate(
            "cert-7",
            TaskId::new("task-1"),
            REVISION,
            full_matrix(),
            2_000,
        );
        let decision = CompletionDecision::evaluate(
            "done-3",
            TaskId::new("task-1"),
            &validation,
            &certification,
            &graph,
            3_000,
        )
        .expect("a decision is produced");
        assert_eq!(decision.state, CompletionState::Completed);
        assert!(decision.blocking_reasons.is_empty());
    }
}
