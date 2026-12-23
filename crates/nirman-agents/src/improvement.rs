//! Improvement hypotheses and proposal inputs (M28; TA §30.1–§30.3;
//! BS §28.4–§28.5).
//!
//! `ImprovementProposal` is the canonical schema of `nirman-schemas.md` §2.26,
//! owned by TA §30.2, and the self-improvement manager that commits one lives
//! in the supervisor. This module is the reasoning side: it clusters
//! recurring failures by fingerprint, validates that a hypothesis carries the
//! seven elements TA §30.1 requires, and classifies a proposal's affected
//! components so a high-risk change cannot be treated as ordinary.
//!
//! Documented rules encoded here:
//!
//! - an improvement proposal must include "evidence frequency, affected task
//!   classes, confidence, expected benefit, possible regressions, scope, and
//!   rollback plan" (TA §30.1), and a single unusual failure is never turned
//!   into a permanent rule (the BS §80.2 three-occurrence fingerprint rule);
//! - changes to "the supervisor, policy engine, credential handling, sandbox,
//!   updater, database migration system, or evidence engine must receive the
//!   highest review level and may not be auto-promoted solely from a
//!   model-generated proposal" (TA §30.2);
//! - the manager "should not modify the active runtime merely because it
//!   found a possible improvement" (TA §30.3).

use std::collections::BTreeMap;
use std::fmt;

use crate::canary::PromotionScope;

/// The minimum number of occurrences before one failure fingerprint may become
/// an improvement hypothesis (BS §80.2 three-occurrence fingerprint rule).
pub const RECURRING_FAILURE_THRESHOLD: usize = 3;

/// What part of the runtime an improvement targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ImprovementTargetClass {
    /// The supervisor.
    Supervisor,
    /// The sandbox.
    Sandbox,
    /// The policy engine.
    PolicyEngine,
    /// Credential handling.
    Credentials,
    /// The updater.
    Updater,
    /// Database migrations.
    Migrations,
    /// The evidence engine.
    EvidenceEngine,
    /// Any other runtime component.
    Standard,
}

impl ImprovementTargetClass {
    /// The seven components TA §30.2 restricts to the highest review level.
    pub const HIGH_RISK: [Self; 7] = [
        Self::Supervisor,
        Self::Sandbox,
        Self::PolicyEngine,
        Self::Credentials,
        Self::Updater,
        Self::Migrations,
        Self::EvidenceEngine,
    ];

    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supervisor => "supervisor",
            Self::Sandbox => "sandbox",
            Self::PolicyEngine => "policy_engine",
            Self::Credentials => "credentials",
            Self::Updater => "updater",
            Self::Migrations => "migrations",
            Self::EvidenceEngine => "evidence_engine",
            Self::Standard => "standard",
        }
    }

    /// Whether this target needs the highest review level.
    pub fn requires_highest_validation(self) -> bool {
        Self::HIGH_RISK.contains(&self)
    }
}

/// The review level a proposal needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImprovementReviewLevel {
    /// The highest review level (TA §30.2).
    Highest,
    /// Ordinary review.
    Standard,
}

impl ImprovementReviewLevel {
    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Highest => "highest",
            Self::Standard => "standard",
        }
    }
}

/// Why an improvement input is inadmissible.
#[derive(Debug, Clone, PartialEq)]
pub enum ImprovementDefect {
    /// The hypothesis identity is empty.
    EmptyHypothesisId,
    /// The hypothesis states nothing.
    EmptyStatement,
    /// The problem statement is empty.
    EmptyProblemStatement,
    /// Fewer than the required occurrences support the hypothesis.
    InsufficientEvidenceFrequency {
        /// The observed frequency.
        observed: u32,
        /// The required frequency.
        required: u32,
    },
    /// No affected task class is named.
    MissingAffectedTaskClasses,
    /// The confidence is not a finite value in `0.0..=1.0`.
    InvalidConfidence {
        /// The offending value.
        value: f64,
    },
    /// The expected benefit is empty.
    EmptyExpectedBenefit,
    /// No possible regression is named.
    MissingPossibleRegressions,
    /// No promotion scope is named.
    MissingScope,
    /// The rollback plan is empty.
    EmptyRollbackPlan,
    /// The proposal identity is empty.
    EmptyProposalId,
    /// No source episode is named.
    MissingSourceEpisodes,
    /// No affected component is named.
    MissingAffectedComponents,
    /// No proposed change is named.
    MissingProposedChanges,
    /// No expected metric is named.
    MissingExpectedMetrics,
    /// The safety impact is empty.
    EmptySafetyImpact,
    /// No test plan entry is named.
    MissingTestPlan,
    /// The approval policy is empty.
    EmptyApprovalPolicy,
    /// An expected metric has no name.
    EmptyMetricName {
        /// The position of the offending metric.
        index: usize,
    },
    /// An expected metric holds a non-finite or negative value.
    InvalidMetricValue {
        /// The position of the offending metric.
        index: usize,
    },
    /// A failure occurrence has no fingerprint.
    EmptyFailureFingerprint,
    /// A failure occurrence has no episode identity.
    EmptyEpisodeId,
}

impl fmt::Display for ImprovementDefect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyHypothesisId => formatter.write_str("the hypothesis identity is empty"),
            Self::EmptyStatement => formatter.write_str("the hypothesis states nothing"),
            Self::EmptyProblemStatement => formatter.write_str("the problem statement is empty"),
            Self::InsufficientEvidenceFrequency { observed, required } => write!(
                formatter,
                "the hypothesis has {observed} occurrences; {required} are required"
            ),
            Self::MissingAffectedTaskClasses => {
                formatter.write_str("no affected task class is named")
            }
            Self::InvalidConfidence { value } => {
                write!(formatter, "confidence {value} is not in 0.0..=1.0")
            }
            Self::EmptyExpectedBenefit => formatter.write_str("the expected benefit is empty"),
            Self::MissingPossibleRegressions => {
                formatter.write_str("no possible regression is named")
            }
            Self::MissingScope => formatter.write_str("no promotion scope is named"),
            Self::EmptyRollbackPlan => formatter.write_str("the rollback plan is empty"),
            Self::EmptyProposalId => formatter.write_str("the proposal identity is empty"),
            Self::MissingSourceEpisodes => formatter.write_str("no source episode is named"),
            Self::MissingAffectedComponents => {
                formatter.write_str("no affected component is named")
            }
            Self::MissingProposedChanges => formatter.write_str("no proposed change is named"),
            Self::MissingExpectedMetrics => formatter.write_str("no expected metric is named"),
            Self::EmptySafetyImpact => formatter.write_str("the safety impact is empty"),
            Self::MissingTestPlan => formatter.write_str("no test plan entry is named"),
            Self::EmptyApprovalPolicy => formatter.write_str("the approval policy is empty"),
            Self::EmptyMetricName { index } => {
                write!(formatter, "expected metric {index} has no name")
            }
            Self::InvalidMetricValue { index } => {
                write!(formatter, "expected metric {index} has an invalid value")
            }
            Self::EmptyFailureFingerprint => {
                formatter.write_str("a failure occurrence has no fingerprint")
            }
            Self::EmptyEpisodeId => {
                formatter.write_str("a failure occurrence has no episode identity")
            }
        }
    }
}

impl std::error::Error for ImprovementDefect {}

/// A hypothesis for one improvement, with the seven elements of TA §30.1.
#[derive(Debug, Clone, PartialEq)]
pub struct ImprovementHypothesis {
    /// The hypothesis identity.
    pub hypothesis_id: String,
    /// The hypothesis, as one declarative statement.
    pub statement: String,
    /// The problem it addresses.
    pub problem_statement: String,
    /// How many times the failure was observed.
    pub evidence_frequency: u32,
    /// The task classes it affects.
    pub affected_task_classes: Vec<String>,
    /// The confidence in `0.0..=1.0`.
    pub confidence: f64,
    /// The expected benefit.
    pub expected_benefit: String,
    /// The regressions it could cause.
    pub possible_regressions: Vec<String>,
    /// The scopes it may be promoted for.
    pub scope: Vec<PromotionScope>,
    /// How it would be rolled back.
    pub rollback_plan: String,
}

impl ImprovementHypothesis {
    /// Validate the seven required elements and the evidence threshold.
    pub fn validate(&self) -> Result<(), ImprovementDefect> {
        if self.hypothesis_id.trim().is_empty() {
            return Err(ImprovementDefect::EmptyHypothesisId);
        }
        if self.statement.trim().is_empty() {
            return Err(ImprovementDefect::EmptyStatement);
        }
        if self.problem_statement.trim().is_empty() {
            return Err(ImprovementDefect::EmptyProblemStatement);
        }
        if self.evidence_frequency < RECURRING_FAILURE_THRESHOLD as u32 {
            return Err(ImprovementDefect::InsufficientEvidenceFrequency {
                observed: self.evidence_frequency,
                required: RECURRING_FAILURE_THRESHOLD as u32,
            });
        }
        if self.affected_task_classes.is_empty() {
            return Err(ImprovementDefect::MissingAffectedTaskClasses);
        }
        if !self.confidence.is_finite() || !(0.0..=1.0).contains(&self.confidence) {
            return Err(ImprovementDefect::InvalidConfidence {
                value: self.confidence,
            });
        }
        if self.expected_benefit.trim().is_empty() {
            return Err(ImprovementDefect::EmptyExpectedBenefit);
        }
        if self.possible_regressions.is_empty() {
            return Err(ImprovementDefect::MissingPossibleRegressions);
        }
        if self.scope.is_empty() {
            return Err(ImprovementDefect::MissingScope);
        }
        if self.rollback_plan.trim().is_empty() {
            return Err(ImprovementDefect::EmptyRollbackPlan);
        }
        Ok(())
    }
}

/// One metric an improvement expects to move.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpectedMetric {
    /// The metric name.
    pub name: String,
    /// The baseline value.
    pub baseline: f64,
    /// The expected value.
    pub expected: f64,
}

impl ExpectedMetric {
    /// Whether the values are finite and non-negative.
    pub fn is_valid(&self) -> bool {
        self.baseline.is_finite()
            && self.expected.is_finite()
            && self.baseline >= 0.0
            && self.expected >= 0.0
    }
}

/// The `ImprovementProposal` record as a reasoning input.
///
/// The twelve fields are the canonical schema fields of
/// `nirman-schemas.md` §2.26. `status` is authority-owned: the reasoning side
/// leaves it unset, exactly as it leaves the proposal's promotion decision to
/// the runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct ImprovementProposal {
    /// `proposalId`.
    pub proposal_id: String,
    /// `sourceEpisodes`.
    pub source_episodes: Vec<String>,
    /// `problemStatement`.
    pub problem_statement: String,
    /// `hypothesis`.
    pub hypothesis: String,
    /// `affectedComponents`.
    pub affected_components: Vec<ImprovementTargetClass>,
    /// `proposedChanges`.
    pub proposed_changes: Vec<String>,
    /// `expectedMetrics`.
    pub expected_metrics: Vec<ExpectedMetric>,
    /// `safetyImpact`.
    pub safety_impact: String,
    /// `testPlan`.
    pub test_plan: Vec<String>,
    /// `rollbackPlan`.
    pub rollback_plan: String,
    /// `approvalPolicy`.
    pub approval_policy: String,
    /// `status`; authority-owned and therefore unset here.
    pub status: Option<String>,
}

impl ImprovementProposal {
    /// Validate the eleven reasoned fields; `status` is authority-owned.
    pub fn validate(&self) -> Result<(), ImprovementDefect> {
        if self.proposal_id.trim().is_empty() {
            return Err(ImprovementDefect::EmptyProposalId);
        }
        if self.source_episodes.is_empty() {
            return Err(ImprovementDefect::MissingSourceEpisodes);
        }
        if self.problem_statement.trim().is_empty() {
            return Err(ImprovementDefect::EmptyProblemStatement);
        }
        if self.hypothesis.trim().is_empty() {
            return Err(ImprovementDefect::EmptyStatement);
        }
        if self.affected_components.is_empty() {
            return Err(ImprovementDefect::MissingAffectedComponents);
        }
        if self.proposed_changes.is_empty() {
            return Err(ImprovementDefect::MissingProposedChanges);
        }
        if self.expected_metrics.is_empty() {
            return Err(ImprovementDefect::MissingExpectedMetrics);
        }
        for (index, metric) in self.expected_metrics.iter().enumerate() {
            if metric.name.trim().is_empty() {
                return Err(ImprovementDefect::EmptyMetricName { index });
            }
            if !metric.is_valid() {
                return Err(ImprovementDefect::InvalidMetricValue { index });
            }
        }
        if self.safety_impact.trim().is_empty() {
            return Err(ImprovementDefect::EmptySafetyImpact);
        }
        if self.test_plan.is_empty() {
            return Err(ImprovementDefect::MissingTestPlan);
        }
        if self.rollback_plan.trim().is_empty() {
            return Err(ImprovementDefect::EmptyRollbackPlan);
        }
        if self.approval_policy.trim().is_empty() {
            return Err(ImprovementDefect::EmptyApprovalPolicy);
        }
        Ok(())
    }

    /// The review level the affected components require.
    pub fn review_level(&self) -> ImprovementReviewLevel {
        if self
            .affected_components
            .iter()
            .any(|component| component.requires_highest_validation())
        {
            ImprovementReviewLevel::Highest
        } else {
            ImprovementReviewLevel::Standard
        }
    }

    /// Whether the highest review level applies.
    pub fn requires_highest_review(&self) -> bool {
        self.review_level() == ImprovementReviewLevel::Highest
    }
}

/// One observed failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureOccurrence {
    /// The stable failure fingerprint.
    pub fingerprint: String,
    /// The task class it occurred in.
    pub task_class: String,
    /// The episode that recorded it.
    pub episode_id: String,
}

/// Failures that share one fingerprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureCluster {
    /// The shared fingerprint.
    pub fingerprint: String,
    /// The distinct occurrences.
    pub occurrences: Vec<FailureOccurrence>,
}

impl FailureCluster {
    /// The number of distinct episodes that support the cluster.
    pub fn evidence_frequency(&self) -> usize {
        self.occurrences.len()
    }

    /// Whether the cluster may become an improvement hypothesis.
    pub fn meets_evidence_threshold(&self) -> bool {
        self.evidence_frequency() >= RECURRING_FAILURE_THRESHOLD
    }

    /// The affected task classes, sorted and deduplicated.
    pub fn task_classes(&self) -> Vec<String> {
        let mut classes: Vec<String> = self
            .occurrences
            .iter()
            .map(|occurrence| occurrence.task_class.clone())
            .collect();
        classes.sort();
        classes.dedup();
        classes
    }
}

/// Group failures by fingerprint, keeping only distinct episodes.
///
/// The result is ordered by fingerprint so two callers with the same inputs get
/// the same clusters.
pub fn cluster_recurring_failures(
    occurrences: &[FailureOccurrence],
) -> Result<Vec<FailureCluster>, ImprovementDefect> {
    let mut by_fingerprint: BTreeMap<&str, Vec<FailureOccurrence>> = BTreeMap::new();
    for occurrence in occurrences {
        if occurrence.fingerprint.trim().is_empty() {
            return Err(ImprovementDefect::EmptyFailureFingerprint);
        }
        if occurrence.episode_id.trim().is_empty() {
            return Err(ImprovementDefect::EmptyEpisodeId);
        }
        let entries = by_fingerprint
            .entry(occurrence.fingerprint.as_str())
            .or_default();
        if !entries
            .iter()
            .any(|entry| entry.episode_id == occurrence.episode_id)
        {
            entries.push(occurrence.clone());
        }
    }
    Ok(by_fingerprint
        .into_iter()
        .map(|(fingerprint, occurrences)| FailureCluster {
            fingerprint: fingerprint.to_owned(),
            occurrences,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hypothesis() -> ImprovementHypothesis {
        ImprovementHypothesis {
            hypothesis_id: "hyp-1".to_owned(),
            statement: "normalize the retry classification".to_owned(),
            problem_statement: "provider timeouts are retried as hard failures".to_owned(),
            evidence_frequency: 3,
            affected_task_classes: vec!["android-build".to_owned()],
            confidence: 0.6,
            expected_benefit: "fewer unnecessary escalations".to_owned(),
            possible_regressions: vec!["a real outage is retried too often".to_owned()],
            scope: vec![PromotionScope::Provider],
            rollback_plan: "restore the previous classifier".to_owned(),
        }
    }

    fn proposal() -> ImprovementProposal {
        ImprovementProposal {
            proposal_id: "proposal-1".to_owned(),
            source_episodes: vec!["episode-1".to_owned()],
            problem_statement: "provider timeouts are retried as hard failures".to_owned(),
            hypothesis: "normalize the retry classification".to_owned(),
            affected_components: vec![ImprovementTargetClass::Standard],
            proposed_changes: vec!["classify timeouts as transient".to_owned()],
            expected_metrics: vec![ExpectedMetric {
                name: "recovery_success_rate".to_owned(),
                baseline: 0.5,
                expected: 0.7,
            }],
            safety_impact: "no authority is widened".to_owned(),
            test_plan: vec!["replay the timeout fixture".to_owned()],
            rollback_plan: "restore the previous classifier".to_owned(),
            approval_policy: "manual".to_owned(),
            status: None,
        }
    }

    #[test]
    fn a_hypothesis_needs_the_seven_documented_elements() {
        assert_eq!(hypothesis().validate(), Ok(()));

        let mut value = hypothesis();
        value.evidence_frequency = 2;
        assert_eq!(
            value.validate(),
            Err(ImprovementDefect::InsufficientEvidenceFrequency {
                observed: 2,
                required: 3
            })
        );

        let mut value = hypothesis();
        value.confidence = 1.5;
        assert_eq!(
            value.validate(),
            Err(ImprovementDefect::InvalidConfidence { value: 1.5 })
        );

        let mut value = hypothesis();
        value.scope.clear();
        assert_eq!(value.validate(), Err(ImprovementDefect::MissingScope));

        let mut value = hypothesis();
        value.rollback_plan.clear();
        assert_eq!(value.validate(), Err(ImprovementDefect::EmptyRollbackPlan));
    }

    #[test]
    fn the_three_occurrence_rule_is_enforced() {
        assert_eq!(RECURRING_FAILURE_THRESHOLD, 3);

        let occurrences = vec![
            FailureOccurrence {
                fingerprint: "fp-1".to_owned(),
                task_class: "android-build".to_owned(),
                episode_id: "ep-1".to_owned(),
            },
            FailureOccurrence {
                fingerprint: "fp-1".to_owned(),
                task_class: "android-build".to_owned(),
                episode_id: "ep-1".to_owned(),
            },
            FailureOccurrence {
                fingerprint: "fp-1".to_owned(),
                task_class: "android-test".to_owned(),
                episode_id: "ep-2".to_owned(),
            },
        ];
        let clusters = cluster_recurring_failures(&occurrences).unwrap();
        assert_eq!(clusters.len(), 1);
        // The repeated episode is one piece of evidence, not two.
        assert_eq!(clusters[0].evidence_frequency(), 2);
        assert!(!clusters[0].meets_evidence_threshold());
        assert_eq!(
            clusters[0].task_classes(),
            vec!["android-build".to_owned(), "android-test".to_owned()]
        );

        let mut occurrences = occurrences;
        occurrences.push(FailureOccurrence {
            fingerprint: "fp-1".to_owned(),
            task_class: "android-test".to_owned(),
            episode_id: "ep-3".to_owned(),
        });
        let clusters = cluster_recurring_failures(&occurrences).unwrap();
        assert!(clusters[0].meets_evidence_threshold());
    }

    #[test]
    fn clusters_are_ordered_by_fingerprint() {
        let occurrences = vec![
            FailureOccurrence {
                fingerprint: "fp-b".to_owned(),
                task_class: "t".to_owned(),
                episode_id: "ep-1".to_owned(),
            },
            FailureOccurrence {
                fingerprint: "fp-a".to_owned(),
                task_class: "t".to_owned(),
                episode_id: "ep-2".to_owned(),
            },
        ];
        let clusters = cluster_recurring_failures(&occurrences).unwrap();
        assert_eq!(clusters[0].fingerprint, "fp-a");
        assert_eq!(clusters[1].fingerprint, "fp-b");
    }

    #[test]
    fn an_incomplete_occurrence_is_rejected() {
        let occurrences = vec![FailureOccurrence {
            fingerprint: "  ".to_owned(),
            task_class: "t".to_owned(),
            episode_id: "ep-1".to_owned(),
        }];
        assert_eq!(
            cluster_recurring_failures(&occurrences),
            Err(ImprovementDefect::EmptyFailureFingerprint)
        );
    }

    #[test]
    fn the_seven_high_risk_components_need_the_highest_review() {
        assert_eq!(ImprovementTargetClass::HIGH_RISK.len(), 7);
        for component in ImprovementTargetClass::HIGH_RISK {
            assert!(component.requires_highest_validation(), "{component:?}");
        }
        assert!(!ImprovementTargetClass::Standard.requires_highest_validation());
    }

    #[test]
    fn a_high_risk_target_raises_the_review_level() {
        let value = proposal();
        assert_eq!(value.review_level(), ImprovementReviewLevel::Standard);
        assert!(!value.requires_highest_review());

        for component in ImprovementTargetClass::HIGH_RISK {
            let mut value = proposal();
            value.affected_components = vec![component];
            assert_eq!(value.review_level(), ImprovementReviewLevel::Highest);
            assert!(value.requires_highest_review(), "{component:?}");
        }
    }

    #[test]
    fn a_proposal_leaves_status_to_the_authority() {
        let value = proposal();
        assert!(value.status.is_none());
        assert_eq!(value.validate(), Ok(()));
    }

    #[test]
    fn a_proposal_needs_source_episodes_metrics_and_a_test_plan() {
        let mut value = proposal();
        value.source_episodes.clear();
        assert_eq!(
            value.validate(),
            Err(ImprovementDefect::MissingSourceEpisodes)
        );

        let mut value = proposal();
        value.expected_metrics.clear();
        assert_eq!(
            value.validate(),
            Err(ImprovementDefect::MissingExpectedMetrics)
        );

        let mut value = proposal();
        value.test_plan.clear();
        assert_eq!(value.validate(), Err(ImprovementDefect::MissingTestPlan));

        let mut value = proposal();
        value.expected_metrics[0].expected = f64::INFINITY;
        assert_eq!(
            value.validate(),
            Err(ImprovementDefect::InvalidMetricValue { index: 0 })
        );
    }
}
