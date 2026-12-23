//! Episode evaluation of a reasoning trajectory (M27; TA §29.1–§29.4;
//! BS §28.3).
//!
//! `EpisodeRecord` is the canonical schema of `nirman-schemas.md` §2.25,
//! owned by TA §29.1, and the supervisor owns its persistence. This module is
//! the reasoning side: it summarizes a trajectory into evidenced findings,
//! names the main weakness deterministically, and compares two evaluation runs
//! on the metrics TA §29.2 defines.
//!
//! The seven weakness areas are exactly the ones M27's exit gate asks the
//! system to distinguish: whether the main weakness was "requirements,
//! context, planning, tool use, editing, environment, or validation". The
//! eleven metrics are exactly the TA §29.2 table. Metrics are diagnostic:
//! they "must not be used to conceal failed tasks or to optimize only for
//! speed at the expense of correctness".

use std::fmt;

/// The seven areas M27's exit gate distinguishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WeaknessArea {
    /// The requirements were wrong or incomplete.
    Requirements,
    /// The context was wrong or missing.
    Context,
    /// The plan was wrong.
    Planning,
    /// A tool was used incorrectly.
    ToolUse,
    /// An edit was incorrect.
    Editing,
    /// The environment was broken.
    Environment,
    /// Validation was missing or wrong.
    Validation,
}

impl WeaknessArea {
    /// Every area, in the order M27's exit gate lists them.
    pub const ALL: [Self; 7] = [
        Self::Requirements,
        Self::Context,
        Self::Planning,
        Self::ToolUse,
        Self::Editing,
        Self::Environment,
        Self::Validation,
    ];

    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Requirements => "requirements",
            Self::Context => "context",
            Self::Planning => "planning",
            Self::ToolUse => "tool_use",
            Self::Editing => "editing",
            Self::Environment => "environment",
            Self::Validation => "validation",
        }
    }
}

/// The terminal class of an evaluated task.
///
/// These are the five classes TA §29.1 requires an `EpisodeRecord` for:
/// "completed, failed, cancelled, recovered, or escalated".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpisodeTerminalClass {
    /// The task completed.
    Completed,
    /// The task failed.
    Failed,
    /// The task was cancelled.
    Cancelled,
    /// The task recovered.
    Recovered,
    /// The task escalated.
    Escalated,
}

impl EpisodeTerminalClass {
    /// Every class, in the order TA §29.1 names them.
    pub const ALL: [Self; 5] = [
        Self::Completed,
        Self::Failed,
        Self::Cancelled,
        Self::Recovered,
        Self::Escalated,
    ];

    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Recovered => "recovered",
            Self::Escalated => "escalated",
        }
    }
}

/// One evidenced observation about a trajectory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrajectoryFinding {
    /// The weakness area.
    pub area: WeaknessArea,
    /// What was observed.
    pub statement: String,
    /// The evidence record that supports it.
    pub evidence_ref: String,
}

/// Why an episode evaluation is inadmissible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EpisodeEvaluationDefect {
    /// The episode identity is empty.
    EmptyEpisodeId,
    /// The task identity is empty.
    EmptyTaskId,
    /// A finding states nothing.
    EmptyStatement {
        /// The position of the offending finding.
        index: usize,
    },
    /// A finding cites no evidence.
    MissingEvidence {
        /// The position of the offending finding.
        index: usize,
    },
}

impl fmt::Display for EpisodeEvaluationDefect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyEpisodeId => formatter.write_str("the episode identity is empty"),
            Self::EmptyTaskId => formatter.write_str("the task identity is empty"),
            Self::EmptyStatement { index } => {
                write!(formatter, "finding {index} states nothing")
            }
            Self::MissingEvidence { index } => {
                write!(formatter, "finding {index} cites no evidence")
            }
        }
    }
}

impl std::error::Error for EpisodeEvaluationDefect {}

/// A summarized evaluation of one trajectory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpisodeEvaluation {
    /// `EpisodeRecord.episodeId`.
    pub episode_id: String,
    /// `EpisodeRecord.taskId`.
    pub task_id: String,
    /// `EpisodeRecord.finalClassification`.
    pub final_classification: EpisodeTerminalClass,
    /// Evidenced findings.
    pub findings: Vec<TrajectoryFinding>,
}

impl EpisodeEvaluation {
    /// Validate the evaluation.
    pub fn validate(&self) -> Result<(), EpisodeEvaluationDefect> {
        if self.episode_id.trim().is_empty() {
            return Err(EpisodeEvaluationDefect::EmptyEpisodeId);
        }
        if self.task_id.trim().is_empty() {
            return Err(EpisodeEvaluationDefect::EmptyTaskId);
        }
        for (index, finding) in self.findings.iter().enumerate() {
            if finding.statement.trim().is_empty() {
                return Err(EpisodeEvaluationDefect::EmptyStatement { index });
            }
            if finding.evidence_ref.trim().is_empty() {
                return Err(EpisodeEvaluationDefect::MissingEvidence { index });
            }
        }
        Ok(())
    }

    /// How many findings each area has.
    pub fn area_counts(&self) -> Vec<(WeaknessArea, usize)> {
        WeaknessArea::ALL
            .iter()
            .copied()
            .map(|area| {
                let count = self
                    .findings
                    .iter()
                    .filter(|finding| finding.area == area)
                    .count();
                (area, count)
            })
            .collect()
    }

    /// The area with the most findings.
    ///
    /// Ties break by the M27 exit-gate order (`WeaknessArea::ALL`), so the
    /// answer is deterministic. `None` means the trajectory produced no
    /// evidenced weakness.
    pub fn main_weakness(&self) -> Option<WeaknessArea> {
        WeaknessArea::ALL
            .iter()
            .copied()
            .map(|area| {
                let count = self
                    .findings
                    .iter()
                    .filter(|finding| finding.area == area)
                    .count();
                (area, count)
            })
            .filter(|(_, count)| *count > 0)
            .reduce(|best, next| if next.1 > best.1 { next } else { best })
            .map(|(area, _)| area)
    }

    /// The areas with no finding at all, in exit-gate order.
    pub fn areas_without_findings(&self) -> Vec<WeaknessArea> {
        WeaknessArea::ALL
            .iter()
            .copied()
            .filter(|area| !self.findings.iter().any(|finding| finding.area == *area))
            .collect()
    }
}

/// One of the eleven runtime quality metrics of TA §29.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QualityMetric {
    /// Percentage of tasks satisfying all required conditions.
    GoalCompletionRate,
    /// Percentage of completion claims with valid evidence.
    EvidenceCompleteness,
    /// Percentage of tasks that break previously passing behavior.
    RegressionRate,
    /// Percentage of failed attempts recovered automatically.
    RecoverySuccessRate,
    /// Whether recovery attempts materially change approach.
    StrategyDiversity,
    /// Verified progress per recovery cycle.
    RepairEfficiency,
    /// Success and failure rates by tool and environment.
    ToolReliability,
    /// Request success, tool-call correctness, and context-overflow rates.
    ProviderReliability,
    /// Candidate pass, rollback, crash, and migration-failure rates.
    SelfUpdateSafety,
    /// Recall-probe pass rate and `PREMISE_MISMATCH` rate.
    AttentionReliability,
    /// Number and category of decisions required per task.
    HumanInterventionRate,
}

impl QualityMetric {
    /// Every metric, in the TA §29.2 table order.
    pub const ALL: [Self; 11] = [
        Self::GoalCompletionRate,
        Self::EvidenceCompleteness,
        Self::RegressionRate,
        Self::RecoverySuccessRate,
        Self::StrategyDiversity,
        Self::RepairEfficiency,
        Self::ToolReliability,
        Self::ProviderReliability,
        Self::SelfUpdateSafety,
        Self::AttentionReliability,
        Self::HumanInterventionRate,
    ];

    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GoalCompletionRate => "goal_completion_rate",
            Self::EvidenceCompleteness => "evidence_completeness",
            Self::RegressionRate => "regression_rate",
            Self::RecoverySuccessRate => "recovery_success_rate",
            Self::StrategyDiversity => "strategy_diversity",
            Self::RepairEfficiency => "repair_efficiency",
            Self::ToolReliability => "tool_reliability",
            Self::ProviderReliability => "provider_reliability",
            Self::SelfUpdateSafety => "self_update_safety",
            Self::AttentionReliability => "attention_reliability",
            Self::HumanInterventionRate => "human_intervention_rate",
        }
    }

    /// Whether a larger value is better.
    ///
    /// A rate that counts defects or interventions is better when it is
    /// smaller; every other metric is a success rate or a capability measure.
    /// Attention reliability is a context-quality input only; a low value
    /// never pauses, throttles, or fails valid work (BS §53.11).
    pub fn higher_is_better(self) -> bool {
        !matches!(self, Self::RegressionRate | Self::HumanInterventionRate)
    }
}

/// The identity an evaluation run is keyed by (M27; TA §29.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluationKey {
    /// The runtime version.
    pub runtime_version: String,
    /// The provider profile.
    pub provider_profile: String,
    /// The model profile.
    pub model_profile: String,
    /// The project type.
    pub project_type: String,
    /// The worker role.
    pub worker_role: String,
}

/// One measured metric in two runs.
#[derive(Debug, Clone, PartialEq)]
pub struct MetricSample {
    /// The metric.
    pub metric: QualityMetric,
    /// The baseline value.
    pub baseline: f64,
    /// The candidate value.
    pub candidate: f64,
}

/// Whether one metric moved in the better direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComparisonOutcome {
    /// The candidate is better.
    Improved,
    /// The candidate is worse.
    Regressed,
    /// Nothing material changed.
    Unchanged,
}

impl ComparisonOutcome {
    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Improved => "improved",
            Self::Regressed => "regressed",
            Self::Unchanged => "unchanged",
        }
    }
}

/// The tolerance under which two metric values are equal.
pub const METRIC_EPSILON: f64 = 1e-9;

impl MetricSample {
    /// The signed movement, in the metric's own direction.
    pub fn change(&self) -> f64 {
        self.candidate - self.baseline
    }

    /// Classify the movement by the metric's direction.
    pub fn outcome(&self) -> ComparisonOutcome {
        let change = self.change();
        if change.abs() <= METRIC_EPSILON {
            return ComparisonOutcome::Unchanged;
        }
        let better = (change > 0.0) == self.metric.higher_is_better();
        if better {
            ComparisonOutcome::Improved
        } else {
            ComparisonOutcome::Regressed
        }
    }

    /// Whether the sample is numerically admissible.
    pub fn is_valid(&self) -> bool {
        self.baseline.is_finite()
            && self.candidate.is_finite()
            && self.baseline >= 0.0
            && self.candidate >= 0.0
    }
}

/// The overall relation of a candidate to its baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComparisonVerdict {
    /// At least one metric improved and none regressed.
    Better,
    /// At least one metric regressed.
    Worse,
    /// No metric moved materially.
    Equivalent,
}

impl ComparisonVerdict {
    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Better => "better",
            Self::Worse => "worse",
            Self::Equivalent => "equivalent",
        }
    }
}

/// A regression comparison of two runs on the same fixture suite.
#[derive(Debug, Clone, PartialEq)]
pub struct RegressionComparison {
    /// The evaluation identity both runs share.
    pub key: EvaluationKey,
    /// The sampled metrics.
    pub samples: Vec<MetricSample>,
}

impl RegressionComparison {
    /// The metrics that regressed.
    pub fn regressions(&self) -> Vec<QualityMetric> {
        self.samples
            .iter()
            .filter(|sample| sample.outcome() == ComparisonOutcome::Regressed)
            .map(|sample| sample.metric)
            .collect()
    }

    /// The metrics that improved.
    pub fn improvements(&self) -> Vec<QualityMetric> {
        self.samples
            .iter()
            .filter(|sample| sample.outcome() == ComparisonOutcome::Improved)
            .map(|sample| sample.metric)
            .collect()
    }

    /// The overall verdict. Any regression makes the candidate worse, even
    /// when another metric improved.
    pub fn verdict(&self) -> ComparisonVerdict {
        if !self.regressions().is_empty() {
            ComparisonVerdict::Worse
        } else if !self.improvements().is_empty() {
            ComparisonVerdict::Better
        } else {
            ComparisonVerdict::Equivalent
        }
    }

    /// Whether every sample is numerically admissible.
    pub fn is_valid(&self) -> bool {
        self.samples.iter().all(MetricSample::is_valid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(area: WeaknessArea, evidence: &str) -> TrajectoryFinding {
        TrajectoryFinding {
            area,
            statement: format!("observed {area:?} weakness"),
            evidence_ref: evidence.to_owned(),
        }
    }

    fn evaluation(findings: Vec<TrajectoryFinding>) -> EpisodeEvaluation {
        EpisodeEvaluation {
            episode_id: "episode-1".to_owned(),
            task_id: "task-1".to_owned(),
            final_classification: EpisodeTerminalClass::Failed,
            findings,
        }
    }

    #[test]
    fn every_terminal_class_is_represented() {
        assert_eq!(EpisodeTerminalClass::ALL.len(), 5);
        let tokens: Vec<&str> = EpisodeTerminalClass::ALL
            .iter()
            .map(|class| class.as_str())
            .collect();
        assert_eq!(
            tokens,
            ["completed", "failed", "cancelled", "recovered", "escalated"]
        );
    }

    #[test]
    fn a_finding_must_be_evidenced() {
        let value = evaluation(vec![finding(WeaknessArea::Planning, "")]);
        assert_eq!(
            value.validate(),
            Err(EpisodeEvaluationDefect::MissingEvidence { index: 0 })
        );

        let mut value = evaluation(vec![finding(WeaknessArea::Planning, "ev-1")]);
        value.findings[0].statement.clear();
        assert_eq!(
            value.validate(),
            Err(EpisodeEvaluationDefect::EmptyStatement { index: 0 })
        );

        assert_eq!(
            evaluation(vec![finding(WeaknessArea::Planning, "ev-1")]).validate(),
            Ok(())
        );
    }

    #[test]
    fn the_main_weakness_is_the_most_frequent_area() {
        let value = evaluation(vec![
            finding(WeaknessArea::Context, "ev-1"),
            finding(WeaknessArea::Planning, "ev-2"),
            finding(WeaknessArea::Planning, "ev-3"),
        ]);
        assert_eq!(value.main_weakness(), Some(WeaknessArea::Planning));
    }

    #[test]
    fn ties_break_by_the_exit_gate_order() {
        let value = evaluation(vec![
            finding(WeaknessArea::Validation, "ev-1"),
            finding(WeaknessArea::Requirements, "ev-2"),
        ]);
        assert_eq!(value.main_weakness(), Some(WeaknessArea::Requirements));
    }

    #[test]
    fn a_trajectory_without_findings_has_no_main_weakness_and_full_coverage() {
        let value = evaluation(vec![]);
        assert_eq!(value.main_weakness(), None);
        assert_eq!(value.areas_without_findings().len(), 7);
        assert_eq!(
            value.area_counts(),
            WeaknessArea::ALL
                .iter()
                .copied()
                .map(|area| (area, 0))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_eleven_metrics_match_the_ta_table() {
        assert_eq!(QualityMetric::ALL.len(), 11);
        assert!(!QualityMetric::RegressionRate.higher_is_better());
        assert!(!QualityMetric::HumanInterventionRate.higher_is_better());
        assert!(QualityMetric::GoalCompletionRate.higher_is_better());
        assert!(QualityMetric::AttentionReliability.higher_is_better());
    }

    #[test]
    fn a_lower_defect_rate_is_an_improvement() {
        let regression_rate = MetricSample {
            metric: QualityMetric::RegressionRate,
            baseline: 0.2,
            candidate: 0.1,
        };
        assert_eq!(regression_rate.outcome(), ComparisonOutcome::Improved);

        let completion_rate = MetricSample {
            metric: QualityMetric::GoalCompletionRate,
            baseline: 0.8,
            candidate: 0.9,
        };
        assert_eq!(completion_rate.outcome(), ComparisonOutcome::Improved);

        let equal = MetricSample {
            metric: QualityMetric::GoalCompletionRate,
            baseline: 0.8,
            candidate: 0.8,
        };
        assert_eq!(equal.outcome(), ComparisonOutcome::Unchanged);
    }

    fn key() -> EvaluationKey {
        EvaluationKey {
            runtime_version: "0.1.0".to_owned(),
            provider_profile: "provider-profile-1".to_owned(),
            model_profile: "model-profile-1".to_owned(),
            project_type: "android".to_owned(),
            worker_role: "coding".to_owned(),
        }
    }

    #[test]
    fn any_regression_makes_the_candidate_worse() {
        let comparison = RegressionComparison {
            key: key(),
            samples: vec![
                MetricSample {
                    metric: QualityMetric::GoalCompletionRate,
                    baseline: 0.8,
                    candidate: 0.9,
                },
                MetricSample {
                    metric: QualityMetric::EvidenceCompleteness,
                    baseline: 0.9,
                    candidate: 0.7,
                },
            ],
        };
        assert_eq!(
            comparison.improvements(),
            vec![QualityMetric::GoalCompletionRate]
        );
        assert_eq!(
            comparison.regressions(),
            vec![QualityMetric::EvidenceCompleteness]
        );
        assert_eq!(comparison.verdict(), ComparisonVerdict::Worse);
    }

    #[test]
    fn an_unchanged_candidate_is_equivalent() {
        let comparison = RegressionComparison {
            key: key(),
            samples: vec![MetricSample {
                metric: QualityMetric::ToolReliability,
                baseline: 0.5,
                candidate: 0.5,
            }],
        };
        assert_eq!(comparison.verdict(), ComparisonVerdict::Equivalent);
    }

    #[test]
    fn non_finite_metrics_are_inadmissible() {
        let comparison = RegressionComparison {
            key: key(),
            samples: vec![MetricSample {
                metric: QualityMetric::ToolReliability,
                baseline: 0.5,
                candidate: f64::NAN,
            }],
        };
        assert!(!comparison.is_valid());
    }
}
