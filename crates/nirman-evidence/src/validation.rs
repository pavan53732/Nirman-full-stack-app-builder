//! `ValidationResult`: the evidence-backed link between an observation and a
//! completion claim (build spec §5.7.4; TA §84.2).
//!
//! The canonical chain is
//! `Observation → EvidenceRecord → ValidationResult → CertificationDecision → CompletionDecision`.
//! A validation result is authoritative for verification and test results
//! (TA §87.1 field provenance) and is a projection over evidence records:
//! it can never be supported by a model summary, because a summary record is
//! refused by the completion-support query.
//!
//! `ValidationResult` has no projected field block; ADR-241 leaves its shape
//! prose-defined at TA §84.2. The Rust fields below are therefore an
//! implementation representation, not a second canonical schema.

use std::collections::BTreeSet;
use std::fmt;

use nirman_domain::ids::{EvidenceId, TaskId};

use crate::graph::{CompletionSupportSummary, EvidenceGraph};

/// The outcome vocabulary of a validation result.
///
/// TA §84.2 makes a `ValidationResult` consume `BuildGateRecord` results, so
/// the five values are exactly `BuildGateRecord.result` of TA §84.1:
/// `VERIFIED | UNVERIFIED | UNAVAILABLE | USER_REQUIRED | FAILED`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ValidationOutcome {
    /// The validation passed.
    Verified,
    /// The validation ran but did not establish a pass.
    Unverified,
    /// The validation could not run in this environment.
    Unavailable,
    /// A user decision is required before the validation can run.
    UserRequired,
    /// The validation ran and failed.
    Failed,
}

impl ValidationOutcome {
    /// The stable token, matching `BuildGateRecord.result`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "VERIFIED",
            Self::Unverified => "UNVERIFIED",
            Self::Unavailable => "UNAVAILABLE",
            Self::UserRequired => "USER_REQUIRED",
            Self::Failed => "FAILED",
        }
    }

    /// Parse one canonical outcome token.
    pub fn parse(token: &str) -> Option<Self> {
        match token {
            "VERIFIED" => Some(Self::Verified),
            "UNVERIFIED" => Some(Self::Unverified),
            "UNAVAILABLE" => Some(Self::Unavailable),
            "USER_REQUIRED" => Some(Self::UserRequired),
            "FAILED" => Some(Self::Failed),
            _ => None,
        }
    }

    /// Whether this outcome can support a completion claim at all.
    pub const fn is_verifying(self) -> bool {
        matches!(self, Self::Verified)
    }

    /// Alias of [`Self::is_verifying`] used by the build-gate vocabulary.
    pub const fn is_verified(self) -> bool {
        self.is_verifying()
    }
}

impl fmt::Display for ValidationOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One validation result: the outcome of one check, bound to the evidence
/// records it consumed.
///
/// `task_id`, `node_id`, and `check_id` identify the validated unit;
/// `project_revision`, `validation_policy_version`, and
/// `environment_identity_id` are the revision and policy identities that
/// invalidate the result when they change (TA §84.2, build spec §5.7.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationResult {
    /// The task the validation belongs to.
    pub task_id: TaskId,
    /// The task-graph node the validation belongs to.
    pub node_id: String,
    /// The check this result validates.
    pub check_id: String,
    /// The project revision the validation observed.
    pub project_revision: String,
    /// The validation policy version in force.
    pub validation_policy_version: String,
    /// The validation environment identity, when the check used one.
    pub environment_identity_id: Option<String>,
    /// The evidence records this result consumed.
    pub evidence_ids: Vec<EvidenceId>,
    /// The `BuildGateRecord` identities this result consumed, when it evaluated
    /// one or more gates of the TA §84.1 matrix.
    pub gate_ids: Vec<String>,
    /// The tests the change affected (TA §87.1 `testsAffected`).
    pub tests_affected: BTreeSet<String>,
    /// The tests that actually ran (TA §87.1 `testsRun`).
    pub tests_run: BTreeSet<String>,
    /// The outcome of the check.
    pub outcome: ValidationOutcome,
    /// When the result was recorded, in milliseconds since the Unix epoch.
    pub recorded_at_ms: u64,
    /// The declared freshness interval, in milliseconds.
    pub freshness_interval_ms: Option<u64>,
}

impl ValidationResult {
    /// Create a result for one check from its outcome and evidence.
    pub fn new(
        task_id: TaskId,
        node_id: impl Into<String>,
        check_id: impl Into<String>,
        project_revision: impl Into<String>,
        outcome: ValidationOutcome,
        evidence_ids: Vec<EvidenceId>,
    ) -> Self {
        Self {
            task_id,
            node_id: node_id.into(),
            check_id: check_id.into(),
            project_revision: project_revision.into(),
            validation_policy_version: String::new(),
            environment_identity_id: None,
            evidence_ids,
            gate_ids: Vec::new(),
            tests_affected: BTreeSet::new(),
            tests_run: BTreeSet::new(),
            outcome,
            recorded_at_ms: 0,
            freshness_interval_ms: None,
        }
    }

    /// The instant the declared freshness interval expires, in milliseconds
    /// since the Unix epoch, or `None` when no interval is declared.
    pub fn expires_at_ms(&self) -> Option<u64> {
        self.freshness_interval_ms
            .map(|interval| self.recorded_at_ms.saturating_add(interval))
    }

    /// Whether the declared freshness interval has elapsed at `now_ms`.
    pub fn is_expired_at(&self, now_ms: u64) -> bool {
        self.expires_at_ms()
            .is_some_and(|expires_at| now_ms >= expires_at)
    }

    /// The affected tests that never ran.
    ///
    /// M20's exit gate: "No requirement is counted validated without an
    /// executed scenario."
    pub fn unrun_affected_tests(&self) -> BTreeSet<String> {
        self.tests_affected
            .difference(&self.tests_run)
            .cloned()
            .collect()
    }

    /// Evaluate this result against the evidence graph without a clock.
    ///
    /// Equivalent to [`ValidationResult::support_at`] with the record's own
    /// expiry instant ignored.
    pub fn support(&self, graph: &EvidenceGraph) -> ValidationSupport<'_> {
        let summary = graph.completion_support_for_all(&self.evidence_ids);
        self.support_with(None, summary)
    }

    /// Evaluate this result against the evidence graph at `now_ms`.
    ///
    /// The result is supported only when its outcome is `VERIFIED`, it cites
    /// at least one evidence record, every affected test ran, its freshness
    /// interval has not elapsed, and every cited record still supports
    /// completion at `now_ms`. A model summary cannot satisfy any of these:
    /// its record is refused as model-authored.
    pub fn support_at(&self, graph: &EvidenceGraph, now_ms: u64) -> ValidationSupport<'_> {
        let summary = graph.completion_support_for_all_at(&self.evidence_ids, now_ms);
        self.support_with(Some(now_ms), summary)
    }

    fn support_with(
        &self,
        now_ms: Option<u64>,
        summary: CompletionSupportSummary,
    ) -> ValidationSupport<'_> {
        let mut refusals = Vec::new();
        if !self.outcome.is_verifying() {
            refusals.push(ValidationRefusal::NonVerifyingOutcome(self.outcome));
        }
        if self.evidence_ids.is_empty() {
            refusals.push(ValidationRefusal::NoEvidence);
        }
        let unrun = self.unrun_affected_tests();
        if !unrun.is_empty() {
            refusals.push(ValidationRefusal::UnrunAffectedTests(unrun));
        }
        if let Some(now_ms) = now_ms
            && let Some(expires_at_ms) = self.expires_at_ms()
            && now_ms >= expires_at_ms
        {
            refusals.push(ValidationRefusal::Expired {
                expires_at_ms,
                evaluated_at_ms: now_ms,
            });
        }
        if !self.evidence_ids.is_empty() && !summary.is_supported() {
            refusals.push(ValidationRefusal::EvidenceRefused(summary));
        }
        ValidationSupport {
            result: self,
            refusals,
        }
    }
}

/// Why a validation result cannot support a completion claim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationRefusal {
    /// The outcome is not `VERIFIED`.
    NonVerifyingOutcome(ValidationOutcome),
    /// The result cites no evidence record.
    NoEvidence,
    /// Some affected tests never ran.
    UnrunAffectedTests(BTreeSet<String>),
    /// The declared freshness interval elapsed.
    Expired {
        /// The instant the interval expired.
        expires_at_ms: u64,
        /// The instant the expiry was evaluated at.
        evaluated_at_ms: u64,
    },
    /// At least one cited evidence record does not support completion.
    EvidenceRefused(CompletionSupportSummary),
}

impl fmt::Display for ValidationRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonVerifyingOutcome(outcome) => {
                write!(
                    formatter,
                    "the validation outcome is {outcome}, not VERIFIED"
                )
            }
            Self::NoEvidence => formatter.write_str("the validation cites no evidence record"),
            Self::UnrunAffectedTests(tests) => write!(
                formatter,
                "affected tests never ran: {}",
                tests.iter().cloned().collect::<Vec<_>>().join(", ")
            ),
            Self::Expired {
                expires_at_ms,
                evaluated_at_ms,
            } => write!(
                formatter,
                "validation freshness expired at {expires_at_ms} (evaluated at {evaluated_at_ms})"
            ),
            Self::EvidenceRefused(summary) => {
                write!(
                    formatter,
                    "{} cited evidence record(s) refused",
                    summary.refusals.len()
                )?;
                for refusal in &summary.refusals {
                    write!(formatter, "; {refusal}")?;
                }
                Ok(())
            }
        }
    }
}

/// The answer to evaluating one validation result against the evidence graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationSupport<'a> {
    /// The evaluated result.
    pub result: &'a ValidationResult,
    /// Every reason the result cannot support completion; empty when it can.
    pub refusals: Vec<ValidationRefusal>,
}

impl ValidationSupport<'_> {
    /// Whether the result may support a completion claim.
    pub fn is_supported(&self) -> bool {
        self.refusals.is_empty()
    }
}
