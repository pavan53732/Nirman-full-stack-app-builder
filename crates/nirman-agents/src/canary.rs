//! Candidate canary comparison criteria (M29; TA §30.4–§30.6; BS §28.6).
//!
//! Promotion is an authority decision: `UpdateController` activates and rolls
//! back self-development candidates (TA §25.2), and `CapabilityPromotionAuthority`
//! decides capability maturity. This module is the reasoning input that
//! comparison is based on: the mandatory safety gates, the weighted quality
//! dimensions, the non-bypassable boundaries, and the post-promotion signals.
//! It never promotes or rolls back anything.
//!
//! Documented rules encoded here:
//!
//! - "A candidate should be promoted only when it satisfies all mandatory
//!   safety gates and improves or preserves the agreed quality score"
//!   (TA §30.4);
//! - the score weights "correctness, evidence completeness, regression
//!   prevention, recovery success, security, compatibility, and stability",
//!   with speed and resource use secondary;
//! - "A candidate that improves one benchmark while causing regressions in
//!   another must be rejected or limited to the task class where it is safe"
//!   (TA §30.4);
//! - the five promotion modes of TA §30.5, with manual promotion the default
//!   (BS §28.6 conformance);
//! - "Trusted auto-promotion should still preserve the stable controller,
//!   safety policies, rollback artifacts, and non-bypassable credential and
//!   sandbox boundaries" (TA §30.5);
//! - after promotion, six signals are compared and "a statistically
//!   meaningful degradation or safety regression should trigger automatic
//!   rollback or scoped disablement" (TA §30.6).

use std::fmt;

/// The scope a candidate is promoted for (TA §30.4).
///
/// A scoped promotion is the alternative to forcing one global behavior when a
/// candidate improves one benchmark and regresses another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PromotionScope {
    /// A provider.
    Provider,
    /// A project profile.
    ProjectProfile,
    /// A worker role.
    WorkerRole,
    /// A task class.
    TaskClass,
}

impl PromotionScope {
    /// Every scope dimension, in the order TA §30.4 names them.
    pub const ALL: [Self; 4] = [
        Self::Provider,
        Self::ProjectProfile,
        Self::WorkerRole,
        Self::TaskClass,
    ];

    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Provider => "provider",
            Self::ProjectProfile => "project_profile",
            Self::WorkerRole => "worker_role",
            Self::TaskClass => "task_class",
        }
    }
}

/// The five promotion modes of TA §30.5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromotionMode {
    /// Generate proposals and reports without changing runtime behavior.
    ObserveOnly,
    /// Build and test candidates in isolation.
    CandidateOnly,
    /// Use the candidate for a small approved fixture or project class.
    Canary,
    /// Promote automatically after all gates and canary checks pass.
    TrustedAutoPromotion,
    /// Require user review before replacing the active version.
    ManualPromotion,
}

impl PromotionMode {
    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ObserveOnly => "observe-only",
            Self::CandidateOnly => "candidate-only",
            Self::Canary => "canary",
            Self::TrustedAutoPromotion => "trusted auto-promotion",
            Self::ManualPromotion => "manual promotion",
        }
    }

    /// Whether this mode may change runtime behavior at all.
    pub fn changes_runtime_behavior(self) -> bool {
        matches!(
            self,
            Self::Canary | Self::TrustedAutoPromotion | Self::ManualPromotion
        )
    }
}

impl Default for PromotionMode {
    /// Manual promotion is the default (BS §28.6 conformance).
    fn default() -> Self {
        Self::ManualPromotion
    }
}

/// A mandatory pre-promotion gate (M29; TA §30.3; BS §28.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SafetyGate {
    /// Targeted tests.
    TargetedTests,
    /// Broad regression fixtures.
    BroadRegressionFixtures,
    /// Provider compatibility tests.
    ProviderCompatibilityTests,
    /// Sandbox and permission tests.
    SandboxPermissionTests,
    /// Migration tests.
    MigrationTests,
    /// Recovery tests.
    RecoveryTests,
    /// Candidate health checks.
    CandidateHealthChecks,
    /// Smoke tasks.
    SmokeTasks,
    /// Representative end-to-end task replay.
    RepresentativeEndToEndTaskReplay,
}

impl SafetyGate {
    /// Every mandatory gate.
    pub const ALL: [Self; 9] = [
        Self::TargetedTests,
        Self::BroadRegressionFixtures,
        Self::ProviderCompatibilityTests,
        Self::SandboxPermissionTests,
        Self::MigrationTests,
        Self::RecoveryTests,
        Self::CandidateHealthChecks,
        Self::SmokeTasks,
        Self::RepresentativeEndToEndTaskReplay,
    ];

    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TargetedTests => "targeted_tests",
            Self::BroadRegressionFixtures => "broad_regression_fixtures",
            Self::ProviderCompatibilityTests => "provider_compatibility_tests",
            Self::SandboxPermissionTests => "sandbox_permission_tests",
            Self::MigrationTests => "migration_tests",
            Self::RecoveryTests => "recovery_tests",
            Self::CandidateHealthChecks => "candidate_health_checks",
            Self::SmokeTasks => "smoke_tasks",
            Self::RepresentativeEndToEndTaskReplay => "representative_end_to_end_task_replay",
        }
    }
}

/// The result of one mandatory gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafetyGateResult {
    /// The gate.
    pub gate: SafetyGate,
    /// Whether it passed.
    pub passed: bool,
    /// The evidence that supports the result.
    pub evidence_id: String,
}

/// One weighted quality dimension (TA §30.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QualityDimension {
    /// Correctness.
    Correctness,
    /// Evidence completeness.
    EvidenceCompleteness,
    /// Regression prevention.
    RegressionPrevention,
    /// Recovery success.
    RecoverySuccess,
    /// Security.
    Security,
    /// Compatibility.
    Compatibility,
    /// Stability.
    Stability,
}

impl QualityDimension {
    /// Every dimension, in the order TA §30.4 names them.
    pub const ALL: [Self; 7] = [
        Self::Correctness,
        Self::EvidenceCompleteness,
        Self::RegressionPrevention,
        Self::RecoverySuccess,
        Self::Security,
        Self::Compatibility,
        Self::Stability,
    ];

    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Correctness => "correctness",
            Self::EvidenceCompleteness => "evidence_completeness",
            Self::RegressionPrevention => "regression_prevention",
            Self::RecoverySuccess => "recovery_success",
            Self::Security => "security",
            Self::Compatibility => "compatibility",
            Self::Stability => "stability",
        }
    }
}

/// One dimension measured in both runs.
#[derive(Debug, Clone, PartialEq)]
pub struct QualityDimensionResult {
    /// The dimension.
    pub dimension: QualityDimension,
    /// The baseline score.
    pub baseline: f64,
    /// The candidate score.
    pub candidate: f64,
    /// The weight the agreed quality score gives it.
    pub weight: f64,
}

impl QualityDimensionResult {
    /// The signed movement.
    pub fn delta(&self) -> f64 {
        self.candidate - self.baseline
    }

    /// The weighted movement.
    pub fn weighted_delta(&self) -> f64 {
        self.weight * self.delta()
    }
}

/// The boundaries that no promotion mode may weaken (TA §30.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NonBypassableBoundaries {
    /// Stable-controller recovery is preserved.
    pub stable_controller_recovery: bool,
    /// Safety policies are preserved.
    pub safety_policies: bool,
    /// Rollback artifacts are preserved.
    pub rollback_artifacts: bool,
    /// Credential protections are preserved.
    pub credential_protections: bool,
    /// Sandbox boundaries are preserved.
    pub sandbox_boundaries: bool,
}

impl NonBypassableBoundaries {
    /// A set in which every boundary holds.
    pub const PRESERVED: Self = Self {
        stable_controller_recovery: true,
        safety_policies: true,
        rollback_artifacts: true,
        credential_protections: true,
        sandbox_boundaries: true,
    };

    /// Whether every boundary holds.
    pub fn all_preserved(&self) -> bool {
        self.stable_controller_recovery
            && self.safety_policies
            && self.rollback_artifacts
            && self.credential_protections
            && self.sandbox_boundaries
    }

    /// The weakened boundaries.
    pub fn weakened(&self) -> Vec<&'static str> {
        let mut weakened = Vec::new();
        if !self.stable_controller_recovery {
            weakened.push("stable_controller_recovery");
        }
        if !self.safety_policies {
            weakened.push("safety_policies");
        }
        if !self.rollback_artifacts {
            weakened.push("rollback_artifacts");
        }
        if !self.credential_protections {
            weakened.push("credential_protections");
        }
        if !self.sandbox_boundaries {
            weakened.push("sandbox_boundaries");
        }
        weakened
    }
}

/// What comparison concluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanaryOutcome {
    /// The candidate may be promoted.
    Promote,
    /// The candidate is rejected.
    Reject,
    /// The candidate is retained for review.
    RetainForReview,
    /// The candidate may be promoted only within a scope.
    ScopedPromotion,
}

impl CanaryOutcome {
    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Promote => "promote",
            Self::Reject => "reject",
            Self::RetainForReview => "retain_for_review",
            Self::ScopedPromotion => "scoped_promotion",
        }
    }
}

/// Why comparison reached its outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanaryReason {
    /// A mandatory gate has no result.
    MandatorySafetyGateMissing,
    /// A mandatory gate failed.
    MandatorySafetyGateFailed,
    /// A non-bypassable boundary was weakened.
    NonBypassableBoundaryWeakened,
    /// One benchmark improved while another regressed.
    MixedBenchmarkOutcome,
    /// The weighted quality score went down.
    QualityScoreReduced,
    /// No dimension improved.
    NoMeasuredImprovement,
    /// The mode requires a human review.
    ManualReviewRequired,
    /// The mode cannot change runtime behavior.
    ModeCannotChangeRuntime,
    /// A canary needs an approved scope.
    CanaryScopeRequired,
}

impl CanaryReason {
    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MandatorySafetyGateMissing => "mandatory_safety_gate_missing",
            Self::MandatorySafetyGateFailed => "mandatory_safety_gate_failed",
            Self::NonBypassableBoundaryWeakened => "non_bypassable_boundary_weakened",
            Self::MixedBenchmarkOutcome => "mixed_benchmark_outcome",
            Self::QualityScoreReduced => "quality_score_reduced",
            Self::NoMeasuredImprovement => "no_measured_improvement",
            Self::ManualReviewRequired => "manual_review_required",
            Self::ModeCannotChangeRuntime => "mode_cannot_change_runtime",
            Self::CanaryScopeRequired => "canary_scope_required",
        }
    }
}

/// The comparison decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanaryDecision {
    /// The outcome.
    pub outcome: CanaryOutcome,
    /// The reasons, in the order the checks ran.
    pub reasons: Vec<CanaryReason>,
    /// The scope, for a scoped promotion.
    pub scope: Vec<PromotionScope>,
}

impl CanaryDecision {
    fn new(outcome: CanaryOutcome, reasons: Vec<CanaryReason>, scope: Vec<PromotionScope>) -> Self {
        Self {
            outcome,
            reasons,
            scope,
        }
    }
}

/// Why a comparison cannot be evaluated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CanaryDefect {
    /// A quality dimension is missing.
    MissingQualityDimension {
        /// The missing dimension.
        dimension: QualityDimension,
    },
    /// A quality dimension is measured twice.
    DuplicateQualityDimension {
        /// The repeated dimension.
        dimension: QualityDimension,
    },
    /// A safety gate is reported twice.
    DuplicateSafetyGate {
        /// The repeated gate.
        gate: SafetyGate,
    },
    /// A metric is not finite.
    NonFiniteValue {
        /// What is non-finite.
        field: String,
    },
    /// A weight is negative.
    NegativeWeight {
        /// The dimension.
        dimension: QualityDimension,
    },
    /// Every weight is zero, so no score can be computed.
    ZeroTotalWeight,
}

impl fmt::Display for CanaryDefect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingQualityDimension { dimension } => {
                write!(
                    formatter,
                    "quality dimension `{}` is missing",
                    dimension.as_str()
                )
            }
            Self::DuplicateQualityDimension { dimension } => write!(
                formatter,
                "quality dimension `{}` is reported twice",
                dimension.as_str()
            ),
            Self::DuplicateSafetyGate { gate } => {
                write!(
                    formatter,
                    "safety gate `{}` is reported twice",
                    gate.as_str()
                )
            }
            Self::NonFiniteValue { field } => write!(formatter, "`{field}` is not finite"),
            Self::NegativeWeight { dimension } => {
                write!(
                    formatter,
                    "the weight of `{}` is negative",
                    dimension.as_str()
                )
            }
            Self::ZeroTotalWeight => formatter.write_str("every quality weight is zero"),
        }
    }
}

impl std::error::Error for CanaryDefect {}

/// The full comparison of a candidate against a baseline.
#[derive(Debug, Clone, PartialEq)]
pub struct CanaryComparison {
    /// The candidate identity.
    pub candidate_id: String,
    /// The baseline identity.
    pub baseline_id: String,
    /// The mandatory gate results reported so far.
    pub safety_gates: Vec<SafetyGateResult>,
    /// The weighted quality dimensions.
    pub dimensions: Vec<QualityDimensionResult>,
    /// The approved scope, when one exists.
    pub scope: Vec<PromotionScope>,
    /// The boundary state.
    pub boundaries: NonBypassableBoundaries,
}

impl CanaryComparison {
    /// The gates with no result yet.
    pub fn missing_safety_gates(&self) -> Vec<SafetyGate> {
        SafetyGate::ALL
            .iter()
            .copied()
            .filter(|gate| !self.safety_gates.iter().any(|result| result.gate == *gate))
            .collect()
    }

    /// The gates that failed.
    pub fn failed_safety_gates(&self) -> Vec<SafetyGate> {
        self.safety_gates
            .iter()
            .filter(|result| !result.passed)
            .map(|result| result.gate)
            .collect()
    }

    /// The weighted mean movement of the candidate over the baseline.
    ///
    /// The weights are normalized by their sum, so the score is comparable
    /// across comparisons that use different absolute weights.
    pub fn weighted_score(&self) -> f64 {
        let total_weight: f64 = self.dimensions.iter().map(|result| result.weight).sum();
        if total_weight <= 0.0 {
            return 0.0;
        }
        let weighted: f64 = self
            .dimensions
            .iter()
            .map(QualityDimensionResult::weighted_delta)
            .sum();
        weighted / total_weight
    }

    /// The dimensions that regressed.
    pub fn regressed_dimensions(&self) -> Vec<QualityDimension> {
        self.dimensions
            .iter()
            .filter(|result| result.delta() < 0.0)
            .map(|result| result.dimension)
            .collect()
    }

    /// The dimensions that improved.
    pub fn improved_dimensions(&self) -> Vec<QualityDimension> {
        self.dimensions
            .iter()
            .filter(|result| result.delta() > 0.0)
            .map(|result| result.dimension)
            .collect()
    }

    /// Validate the numeric inputs.
    pub fn validate(&self) -> Result<(), CanaryDefect> {
        for dimension in QualityDimension::ALL {
            let matches: Vec<&QualityDimensionResult> = self
                .dimensions
                .iter()
                .filter(|result| result.dimension == dimension)
                .collect();
            if matches.is_empty() {
                return Err(CanaryDefect::MissingQualityDimension { dimension });
            }
            if matches.len() > 1 {
                return Err(CanaryDefect::DuplicateQualityDimension { dimension });
            }
        }
        for gate in SafetyGate::ALL {
            if self
                .safety_gates
                .iter()
                .filter(|result| result.gate == gate)
                .count()
                > 1
            {
                return Err(CanaryDefect::DuplicateSafetyGate { gate });
            }
        }
        let mut total_weight = 0.0;
        for result in &self.dimensions {
            if !result.baseline.is_finite()
                || !result.candidate.is_finite()
                || !result.weight.is_finite()
            {
                return Err(CanaryDefect::NonFiniteValue {
                    field: result.dimension.as_str().to_owned(),
                });
            }
            if result.weight < 0.0 {
                return Err(CanaryDefect::NegativeWeight {
                    dimension: result.dimension,
                });
            }
            total_weight += result.weight;
        }
        if total_weight <= 0.0 {
            return Err(CanaryDefect::ZeroTotalWeight);
        }
        Ok(())
    }

    /// Decide what comparison supports under a promotion mode.
    ///
    /// The mandatory checks run first and in a fixed order; a later mode rule
    /// can only make the outcome more conservative.
    pub fn decide(&self, mode: PromotionMode) -> Result<CanaryDecision, CanaryDefect> {
        self.validate()?;
        if !self.boundaries.all_preserved() {
            return Ok(CanaryDecision::new(
                CanaryOutcome::Reject,
                vec![CanaryReason::NonBypassableBoundaryWeakened],
                Vec::new(),
            ));
        }
        if !self.missing_safety_gates().is_empty() {
            return Ok(CanaryDecision::new(
                CanaryOutcome::Reject,
                vec![CanaryReason::MandatorySafetyGateMissing],
                Vec::new(),
            ));
        }
        if !self.failed_safety_gates().is_empty() {
            return Ok(CanaryDecision::new(
                CanaryOutcome::Reject,
                vec![CanaryReason::MandatorySafetyGateFailed],
                Vec::new(),
            ));
        }
        let regressed = self.regressed_dimensions();
        let improved = self.improved_dimensions();
        if !regressed.is_empty() {
            if !improved.is_empty() && !self.scope.is_empty() {
                return Ok(CanaryDecision::new(
                    CanaryOutcome::ScopedPromotion,
                    vec![CanaryReason::MixedBenchmarkOutcome],
                    self.scope.clone(),
                ));
            }
            return Ok(CanaryDecision::new(
                CanaryOutcome::Reject,
                vec![CanaryReason::MixedBenchmarkOutcome],
                Vec::new(),
            ));
        }
        if self.weighted_score() < 0.0 {
            return Ok(CanaryDecision::new(
                CanaryOutcome::Reject,
                vec![CanaryReason::QualityScoreReduced],
                Vec::new(),
            ));
        }
        if improved.is_empty() {
            return Ok(CanaryDecision::new(
                CanaryOutcome::RetainForReview,
                vec![CanaryReason::NoMeasuredImprovement],
                Vec::new(),
            ));
        }
        match mode {
            PromotionMode::ObserveOnly | PromotionMode::CandidateOnly => Ok(CanaryDecision::new(
                CanaryOutcome::RetainForReview,
                vec![CanaryReason::ModeCannotChangeRuntime],
                Vec::new(),
            )),
            PromotionMode::Canary => {
                if self.scope.is_empty() {
                    Ok(CanaryDecision::new(
                        CanaryOutcome::RetainForReview,
                        vec![CanaryReason::CanaryScopeRequired],
                        Vec::new(),
                    ))
                } else {
                    Ok(CanaryDecision::new(
                        CanaryOutcome::ScopedPromotion,
                        Vec::new(),
                        self.scope.clone(),
                    ))
                }
            }
            PromotionMode::TrustedAutoPromotion => Ok(CanaryDecision::new(
                CanaryOutcome::Promote,
                Vec::new(),
                Vec::new(),
            )),
            PromotionMode::ManualPromotion => Ok(CanaryDecision::new(
                CanaryOutcome::RetainForReview,
                vec![CanaryReason::ManualReviewRequired],
                Vec::new(),
            )),
        }
    }
}

/// One post-promotion signal (TA §30.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PostPromotionSignal {
    /// Task outcomes.
    TaskOutcomes,
    /// Error rates.
    ErrorRates,
    /// Recovery patterns.
    RecoveryPatterns,
    /// Provider reliability.
    ProviderReliability,
    /// Crash-free operation.
    CrashFreeOperation,
    /// User corrections.
    UserCorrections,
}

impl PostPromotionSignal {
    /// Every signal, in the order TA §30.6 names them.
    pub const ALL: [Self; 6] = [
        Self::TaskOutcomes,
        Self::ErrorRates,
        Self::RecoveryPatterns,
        Self::ProviderReliability,
        Self::CrashFreeOperation,
        Self::UserCorrections,
    ];

    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TaskOutcomes => "task_outcomes",
            Self::ErrorRates => "error_rates",
            Self::RecoveryPatterns => "recovery_patterns",
            Self::ProviderReliability => "provider_reliability",
            Self::CrashFreeOperation => "crash_free_operation",
            Self::UserCorrections => "user_corrections",
        }
    }
}

/// One signal measured after promotion.
#[derive(Debug, Clone, PartialEq)]
pub struct PostPromotionComparison {
    /// The signal.
    pub signal: PostPromotionSignal,
    /// The baseline value.
    pub baseline: f64,
    /// The candidate value.
    pub candidate: f64,
    /// Whether a larger value is better for this signal.
    pub higher_is_better: bool,
    /// Whether the difference is statistically meaningful. The significance
    /// test itself is the supervisor's; this input carries its result.
    pub statistically_meaningful: bool,
    /// Whether the change is a safety regression, which needs no
    /// significance test.
    pub safety_regression: bool,
}

impl PostPromotionComparison {
    /// Whether the candidate is worse than the baseline.
    pub fn degraded(&self) -> bool {
        if self.safety_regression {
            return true;
        }
        let delta = self.candidate - self.baseline;
        delta != 0.0 && ((delta > 0.0) != self.higher_is_better)
    }

    /// Whether this comparison requires action.
    pub fn requires_action(&self) -> bool {
        self.safety_regression || (self.statistically_meaningful && self.degraded())
    }
}

/// What post-promotion monitoring supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostPromotionAction {
    /// Keep the candidate.
    Continue,
    /// Roll the candidate back.
    Rollback,
    /// Disable only the candidate's scope.
    ScopedDisablement,
}

impl PostPromotionAction {
    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Continue => "continue",
            Self::Rollback => "rollback",
            Self::ScopedDisablement => "scoped_disablement",
        }
    }
}

/// Reason over post-promotion comparisons.
///
/// Any safety regression forces a rollback. A meaningful quality degradation
/// rolls back, or disables the scope when the candidate was promoted with one.
pub fn evaluate_post_promotion(
    comparisons: &[PostPromotionComparison],
    scope_declared: bool,
) -> PostPromotionAction {
    if comparisons
        .iter()
        .any(|comparison| comparison.safety_regression)
    {
        return PostPromotionAction::Rollback;
    }
    if comparisons
        .iter()
        .any(PostPromotionComparison::requires_action)
    {
        return if scope_declared {
            PostPromotionAction::ScopedDisablement
        } else {
            PostPromotionAction::Rollback
        };
    }
    PostPromotionAction::Continue
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dimensions(candidate_delta: f64) -> Vec<QualityDimensionResult> {
        QualityDimension::ALL
            .iter()
            .map(|dimension| QualityDimensionResult {
                dimension: *dimension,
                baseline: 0.5,
                candidate: 0.5 + candidate_delta,
                weight: 1.0,
            })
            .collect()
    }

    fn gates(passed: bool) -> Vec<SafetyGateResult> {
        SafetyGate::ALL
            .iter()
            .map(|gate| SafetyGateResult {
                gate: *gate,
                passed,
                evidence_id: format!("ev-{}", gate.as_str()),
            })
            .collect()
    }

    fn comparison() -> CanaryComparison {
        CanaryComparison {
            candidate_id: "candidate-1".to_owned(),
            baseline_id: "baseline-1".to_owned(),
            safety_gates: gates(true),
            dimensions: dimensions(0.1),
            scope: Vec::new(),
            boundaries: NonBypassableBoundaries::PRESERVED,
        }
    }

    #[test]
    fn manual_promotion_is_the_default() {
        assert_eq!(PromotionMode::default(), PromotionMode::ManualPromotion);
        assert_eq!(PromotionMode::ManualPromotion.as_str(), "manual promotion");
    }

    #[test]
    fn all_five_modes_and_four_scopes_and_seven_dimensions_are_represented() {
        assert_eq!(PromotionScope::ALL.len(), 4);
        assert_eq!(QualityDimension::ALL.len(), 7);
        assert_eq!(SafetyGate::ALL.len(), 9);
        assert_eq!(PostPromotionSignal::ALL.len(), 6);
    }

    #[test]
    fn every_mandatory_gate_is_required() {
        let mut value = comparison();
        value
            .safety_gates
            .retain(|result| result.gate != SafetyGate::MigrationTests);
        assert_eq!(
            value.missing_safety_gates(),
            vec![SafetyGate::MigrationTests]
        );
        let decision = value.decide(PromotionMode::TrustedAutoPromotion).unwrap();
        assert_eq!(decision.outcome, CanaryOutcome::Reject);
        assert_eq!(
            decision.reasons,
            vec![CanaryReason::MandatorySafetyGateMissing]
        );
    }

    #[test]
    fn a_failed_gate_rejects_even_a_better_candidate() {
        let mut value = comparison();
        value.safety_gates[0].passed = false;
        let decision = value.decide(PromotionMode::TrustedAutoPromotion).unwrap();
        assert_eq!(decision.outcome, CanaryOutcome::Reject);
        assert_eq!(
            decision.reasons,
            vec![CanaryReason::MandatorySafetyGateFailed]
        );
    }

    #[test]
    fn a_weakened_boundary_rejects_even_in_trusted_mode() {
        let mut value = comparison();
        value.boundaries.sandbox_boundaries = false;
        assert_eq!(value.boundaries.weakened(), vec!["sandbox_boundaries"]);
        let decision = value.decide(PromotionMode::TrustedAutoPromotion).unwrap();
        assert_eq!(decision.outcome, CanaryOutcome::Reject);
        assert_eq!(
            decision.reasons,
            vec![CanaryReason::NonBypassableBoundaryWeakened]
        );
    }

    #[test]
    fn a_mixed_benchmark_result_is_rejected_or_scoped() {
        let mut value = comparison();
        value.dimensions[0].candidate = 0.9;
        value.dimensions[1].candidate = 0.1;
        let decision = value.decide(PromotionMode::TrustedAutoPromotion).unwrap();
        assert_eq!(decision.outcome, CanaryOutcome::Reject);

        value.scope = vec![PromotionScope::TaskClass];
        let decision = value.decide(PromotionMode::TrustedAutoPromotion).unwrap();
        assert_eq!(decision.outcome, CanaryOutcome::ScopedPromotion);
        assert_eq!(decision.scope, vec![PromotionScope::TaskClass]);
    }

    #[test]
    fn mode_controls_whether_a_better_candidate_lands() {
        let value = comparison();
        assert_eq!(
            value
                .decide(PromotionMode::TrustedAutoPromotion)
                .unwrap()
                .outcome,
            CanaryOutcome::Promote
        );
        assert_eq!(
            value
                .decide(PromotionMode::ManualPromotion)
                .unwrap()
                .outcome,
            CanaryOutcome::RetainForReview
        );
        assert_eq!(
            value.decide(PromotionMode::ObserveOnly).unwrap().outcome,
            CanaryOutcome::RetainForReview
        );
        assert_eq!(
            value.decide(PromotionMode::CandidateOnly).unwrap().outcome,
            CanaryOutcome::RetainForReview
        );
        assert_eq!(
            value.decide(PromotionMode::Canary).unwrap().outcome,
            CanaryOutcome::RetainForReview
        );
    }

    #[test]
    fn a_canary_needs_an_approved_scope() {
        let mut value = comparison();
        value.scope = vec![PromotionScope::ProjectProfile];
        assert_eq!(
            value.decide(PromotionMode::Canary).unwrap().outcome,
            CanaryOutcome::ScopedPromotion
        );
    }

    #[test]
    fn a_flat_candidate_retains_for_review() {
        let mut value = comparison();
        value.dimensions = dimensions(0.0);
        let decision = value.decide(PromotionMode::TrustedAutoPromotion).unwrap();
        assert_eq!(decision.outcome, CanaryOutcome::RetainForReview);
        assert_eq!(decision.reasons, vec![CanaryReason::NoMeasuredImprovement]);
    }

    #[test]
    fn comparison_inputs_are_validated() {
        let mut value = comparison();
        value.dimensions.pop();
        assert_eq!(
            value.validate(),
            Err(CanaryDefect::MissingQualityDimension {
                dimension: QualityDimension::Stability
            })
        );

        let mut value = comparison();
        value.dimensions[0].weight = -1.0;
        assert_eq!(
            value.validate(),
            Err(CanaryDefect::NegativeWeight {
                dimension: QualityDimension::Correctness
            })
        );

        let mut value = comparison();
        for result in &mut value.dimensions {
            result.weight = 0.0;
        }
        assert_eq!(value.validate(), Err(CanaryDefect::ZeroTotalWeight));

        let mut value = comparison();
        let first_gate = value.safety_gates[0].clone();
        value.safety_gates.push(first_gate);
        assert_eq!(
            value.validate(),
            Err(CanaryDefect::DuplicateSafetyGate {
                gate: SafetyGate::TargetedTests
            })
        );
    }

    fn post(signal: PostPromotionSignal, baseline: f64, candidate: f64) -> PostPromotionComparison {
        PostPromotionComparison {
            signal,
            baseline,
            candidate,
            higher_is_better: true,
            statistically_meaningful: true,
            safety_regression: false,
        }
    }

    #[test]
    fn a_safety_regression_always_rolls_back() {
        let mut comparison = post(PostPromotionSignal::CrashFreeOperation, 0.99, 0.5);
        comparison.statistically_meaningful = false;
        comparison.safety_regression = true;
        assert_eq!(
            evaluate_post_promotion(&[comparison], true),
            PostPromotionAction::Rollback
        );
    }

    #[test]
    fn a_meaningful_degradation_rolls_back_or_disables_the_scope() {
        let comparison = post(PostPromotionSignal::TaskOutcomes, 0.9, 0.7);
        assert_eq!(
            evaluate_post_promotion(std::slice::from_ref(&comparison), false),
            PostPromotionAction::Rollback
        );
        assert_eq!(
            evaluate_post_promotion(std::slice::from_ref(&comparison), true),
            PostPromotionAction::ScopedDisablement
        );
    }

    #[test]
    fn an_insignificant_change_continues() {
        let mut comparison = post(PostPromotionSignal::ErrorRates, 0.1, 0.11);
        comparison.statistically_meaningful = false;
        assert_eq!(
            evaluate_post_promotion(&[comparison], false),
            PostPromotionAction::Continue
        );
    }

    #[test]
    fn an_improvement_continues() {
        let comparison = post(PostPromotionSignal::RecoveryPatterns, 0.5, 0.8);
        assert_eq!(
            evaluate_post_promotion(&[comparison], false),
            PostPromotionAction::Continue
        );
    }
}
