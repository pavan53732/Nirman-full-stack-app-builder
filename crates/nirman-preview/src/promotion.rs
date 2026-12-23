//! The preview promotion gate (TA §73.5.1; build spec §69.3).
//!
//! Only this gate can confer the [`PreviewLabel::Verified`] label. A
//! screenshot, a model claim, a UI hierarchy, a Logcat line, or a successful
//! build may contribute evidence, but none of them can independently promote a
//! preview. The gate returns a [`VerifiedPromotion`] token whose constructor is
//! private, so a projection can only accept verification that the gate
//! admitted.
//!
//! The gate consumes a recorded [`EvidenceRecord`] together with the
//! [`EvidenceGraph`] that assigned its freshness and provenance. Those two
//! values are authority state, not record fields, so they cannot be supplied by
//! the caller: a PREDICTED or SIMULATED decision has no `Current`, `Observed`,
//! `PASSED` record behind it and is refused with a typed [`PromotionRefusal`].
//!
//! Time-based expiry is evaluated by the authority: call
//! [`EvidenceGraph::expire_freshness`] or query
//! [`EvidenceGraph::completion_support_at`] before offering a record. The gate
//! consumes the freshness the authority has assigned.

use nirman_domain::ids::{CheckpointId, EvidenceId, PreviewId};
use nirman_evidence::{
    CompletionRefusalKind, CompletionSupport, EvidenceGraph, EvidenceProvenance, EvidenceRecord,
    EvidenceResult, InvalidationReason,
};

/// The candidate preview identity a promotion decision is about.
///
/// Every field must be non-empty and must match the offered evidence record:
/// promotion binds the exact preview revision, the checkpoint it was built
/// from, the emulator device, and the active emulator session. The project
/// revision and artifact fingerprint are optional because the single-record
/// [`PreviewPromotionGate::admit`] path predates them; a profile evaluation
/// checks every identity the candidate declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromotionCandidate {
    /// The preview revision the candidate would promote.
    pub preview_revision_id: PreviewId,
    /// The checkpoint the candidate was built from.
    pub checkpoint_id: CheckpointId,
    /// The emulator device identity.
    pub device_id: String,
    /// The active emulator session identity.
    pub emulator_session_id: String,
    /// The project revision the candidate belongs to, when declared.
    pub project_revision_id: Option<String>,
    /// The built artifact fingerprint, when declared.
    pub artifact_fingerprint: Option<String>,
}

impl PromotionCandidate {
    /// Build a candidate identity.
    pub fn new(
        preview_revision_id: PreviewId,
        checkpoint_id: CheckpointId,
        device_id: impl Into<String>,
        emulator_session_id: impl Into<String>,
    ) -> Self {
        Self {
            preview_revision_id,
            checkpoint_id,
            device_id: device_id.into(),
            emulator_session_id: emulator_session_id.into(),
            project_revision_id: None,
            artifact_fingerprint: None,
        }
    }

    /// Declare the project revision this candidate belongs to.
    #[must_use]
    pub fn with_project_revision_id(mut self, project_revision_id: impl Into<String>) -> Self {
        self.project_revision_id = Some(project_revision_id.into());
        self
    }

    /// Declare the artifact fingerprint this candidate was built into.
    #[must_use]
    pub fn with_artifact_fingerprint(mut self, artifact_fingerprint: impl Into<String>) -> Self {
        self.artifact_fingerprint = Some(artifact_fingerprint.into());
        self
    }

    fn is_complete(&self) -> bool {
        !self.preview_revision_id.as_str().is_empty()
            && !self.checkpoint_id.as_str().is_empty()
            && !self.device_id.trim().is_empty()
            && !self.emulator_session_id.trim().is_empty()
    }
}

/// Why the promotion gate refused to confer verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromotionRefusal {
    /// The record is not registered with the evidence authority.
    UnknownEvidence {
        /// The unregistered record.
        evidence_id: EvidenceId,
    },
    /// The authority holds a different record under this identity.
    RecordMismatch {
        /// The identity whose recorded content differs.
        evidence_id: EvidenceId,
    },
    /// A newer record supersedes this one.
    Superseded {
        /// The record that supersedes it.
        superseded_by: EvidenceId,
    },
    /// A dependency changed after the record was produced.
    Stale {
        /// The reason the authority recorded, when one exists.
        reason: Option<Box<InvalidationReason>>,
    },
    /// The record was deterministically invalidated.
    Invalidated {
        /// The reason the authority recorded, when one exists.
        reason: Option<Box<InvalidationReason>>,
    },
    /// The recorded result is not `PASSED`.
    FailedValidation {
        /// The recorded result.
        result: EvidenceResult,
    },
    /// The record is marked `NOT_REPRODUCIBLE`.
    NotReproducible,
    /// A model or worker asserted the record without an observation.
    ModelAuthored {
        /// The recorded provenance class.
        provenance: EvidenceProvenance,
    },
    /// The candidate identity is missing a required value.
    IncompleteCandidate,
    /// The record names a different preview revision.
    PreviewRevisionMismatch {
        /// The candidate revision.
        expected: PreviewId,
        /// The revision the record names.
        actual: Option<PreviewId>,
    },
    /// The record names a different checkpoint.
    CheckpointMismatch {
        /// The candidate checkpoint.
        expected: CheckpointId,
        /// The checkpoint the record names.
        actual: Option<CheckpointId>,
    },
    /// The record names a different emulator device.
    DeviceIdentityMismatch {
        /// The candidate device.
        expected: String,
        /// The device the record names.
        actual: Option<String>,
    },
    /// The record names a different emulator session.
    EmulatorSessionMismatch {
        /// The candidate session.
        expected: String,
        /// The session the record names.
        actual: String,
    },
    /// The record names a different project revision.
    ProjectRevisionMismatch {
        /// The candidate project revision.
        expected: String,
        /// The project revision the record names.
        actual: Option<String>,
    },
    /// A build or artifact record does not bind the candidate artifact.
    ArtifactBindingMismatch {
        /// The candidate artifact fingerprint.
        expected: String,
        /// The artifact references the record carries.
        actual: Vec<String>,
    },
}

/// Proof that the promotion gate admitted verification for one revision.
///
/// The token has no public constructor: it can only be produced by
/// [`PreviewPromotionGate::admit`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedPromotion {
    evidence_id: EvidenceId,
    evidence_ids: std::collections::BTreeSet<EvidenceId>,
    preview_revision_id: PreviewId,
    checkpoint_id: CheckpointId,
    device_id: String,
    emulator_session_id: String,
}

impl VerifiedPromotion {
    fn admitted(
        candidate: &PromotionCandidate,
        evidence_ids: std::collections::BTreeSet<EvidenceId>,
    ) -> Self {
        let evidence_id = evidence_ids
            .iter()
            .next()
            .cloned()
            .unwrap_or_else(|| EvidenceId::new(""));
        Self {
            evidence_id,
            evidence_ids,
            preview_revision_id: candidate.preview_revision_id.clone(),
            checkpoint_id: candidate.checkpoint_id.clone(),
            device_id: candidate.device_id.clone(),
            emulator_session_id: candidate.emulator_session_id.clone(),
        }
    }

    /// The evidence record that supported the promotion.
    #[must_use]
    pub fn evidence_id(&self) -> &EvidenceId {
        &self.evidence_id
    }

    /// Every evidence record that supported the promotion, sorted.
    #[must_use]
    pub fn evidence_ids(&self) -> &std::collections::BTreeSet<EvidenceId> {
        &self.evidence_ids
    }

    /// The preview revision this promotion verifies.
    #[must_use]
    pub fn preview_revision_id(&self) -> &str {
        self.preview_revision_id.as_str()
    }

    /// The checkpoint the verified revision was built from.
    #[must_use]
    pub fn checkpoint_id(&self) -> &CheckpointId {
        &self.checkpoint_id
    }

    /// The emulator device the verified revision ran on.
    #[must_use]
    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    /// The emulator session the verified revision ran in.
    #[must_use]
    pub fn emulator_session_id(&self) -> &str {
        &self.emulator_session_id
    }
}

/// The deterministic gate that alone can confer [`PreviewLabel::Verified`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PreviewPromotionGate;

impl PreviewPromotionGate {
    /// Admit verification only for current, observed, passing, reproducible
    /// evidence that binds the candidate identity.
    ///
    /// The record must be the one the authority holds, and the authority must
    /// report it `Current`, non-superseded, `PASSED`, not `NOT_REPRODUCIBLE`,
    /// and [`EvidenceProvenance::Observed`]. The record's preview revision,
    /// checkpoint, device identity, and emulator session must then equal the
    /// candidate's. Every failure is a typed [`PromotionRefusal`].
    ///
    /// # Errors
    ///
    /// Returns a [`PromotionRefusal`] for unknown or mismatched records,
    /// superseded, stale, or invalidated evidence, a non-passing result,
    /// non-reproducible evidence, model-authored evidence, an incomplete
    /// candidate, or an identity mismatch.
    pub fn admit(
        &self,
        record: &EvidenceRecord,
        authority: &EvidenceGraph,
        candidate: &PromotionCandidate,
    ) -> Result<VerifiedPromotion, PromotionRefusal> {
        if candidate.preview_revision_id.as_str().is_empty()
            || candidate.checkpoint_id.as_str().is_empty()
            || candidate.device_id.trim().is_empty()
            || candidate.emulator_session_id.trim().is_empty()
        {
            return Err(PromotionRefusal::IncompleteCandidate);
        }
        match authority.record(&record.evidence_id) {
            None => {
                return Err(PromotionRefusal::UnknownEvidence {
                    evidence_id: record.evidence_id.clone(),
                });
            }
            Some(stored) if stored != record => {
                return Err(PromotionRefusal::RecordMismatch {
                    evidence_id: record.evidence_id.clone(),
                });
            }
            Some(_) => {}
        }
        match authority.completion_support(&record.evidence_id) {
            CompletionSupport::Supported { .. } => {}
            CompletionSupport::Refused { refusal } => {
                return Err(refusal_from_completion(&refusal.evidence_id, refusal.kind));
            }
        }
        if record.preview_revision_id.as_ref() != Some(&candidate.preview_revision_id) {
            return Err(PromotionRefusal::PreviewRevisionMismatch {
                expected: candidate.preview_revision_id.clone(),
                actual: record.preview_revision_id.clone(),
            });
        }
        if record.checkpoint_id.as_ref() != Some(&candidate.checkpoint_id) {
            return Err(PromotionRefusal::CheckpointMismatch {
                expected: candidate.checkpoint_id.clone(),
                actual: record.checkpoint_id.clone(),
            });
        }
        if record.device_identity.as_deref() != Some(candidate.device_id.as_str()) {
            return Err(PromotionRefusal::DeviceIdentityMismatch {
                expected: candidate.device_id.clone(),
                actual: record.device_identity.clone(),
            });
        }
        if record.session_id != candidate.emulator_session_id {
            return Err(PromotionRefusal::EmulatorSessionMismatch {
                expected: candidate.emulator_session_id.clone(),
                actual: record.session_id.clone(),
            });
        }
        Ok(VerifiedPromotion::admitted(
            candidate,
            std::collections::BTreeSet::from([record.evidence_id.clone()]),
        ))
    }

    /// Evaluate the complete required evidence profile for one candidate
    /// (TA §73.5.1).
    ///
    /// A candidate may become `VERIFIED` and replace the active
    /// last-known-good preview only when every required category is present
    /// and every record is the authority's own current, observed, passing,
    /// reproducible record bound to the candidate's source revision,
    /// checkpoint, artifact, device, and emulator session, with no
    /// invalidation. A screenshot, a model claim, or a successful build alone
    /// can never fill the profile.
    ///
    /// Precedence is deterministic: a declared policy block or unavailable
    /// environment is reported first (no evidence can clear it), then profile
    /// structure, then per-record identity, then per-record validation.
    #[must_use]
    pub fn evaluate(
        &self,
        authority: &EvidenceGraph,
        candidate: &PromotionCandidate,
        profile: &RequiredEvidenceProfile,
        blockers: &PromotionBlockers,
    ) -> PromotionDecision {
        if let Some(reason) = &blockers.policy_blocked {
            return PromotionDecision::PolicyBlocked {
                reason: reason.clone(),
            };
        }
        if let Some(reason) = &blockers.environment_unavailable {
            return PromotionDecision::EnvironmentUnavailable {
                reason: reason.clone(),
            };
        }
        if !candidate.is_complete() {
            return PromotionDecision::MissingEvidence {
                kind: None,
                evidence_ids: Vec::new(),
            };
        }
        let mut admitted = std::collections::BTreeSet::new();
        for kind in PromotionEvidenceKind::ALL {
            let required = profile.slot(kind);
            if required.is_empty() {
                return PromotionDecision::MissingEvidence {
                    kind: Some(kind),
                    evidence_ids: Vec::new(),
                };
            }
            for evidence_id in required {
                match self.check_profile_record(authority, candidate, kind, evidence_id) {
                    Ok(()) => {
                        admitted.insert(evidence_id.clone());
                    }
                    Err(decision) => return *decision,
                }
            }
        }
        PromotionDecision::Pass {
            promotion: Box::new(VerifiedPromotion::admitted(candidate, admitted)),
        }
    }

    /// Admit the complete required evidence profile, returning the promotion
    /// token or the typed refusal that prevented it.
    ///
    /// # Errors
    ///
    /// Returns the [`PromotionDecision`] reported by
    /// [`PreviewPromotionGate::evaluate`] whenever it is not
    /// [`PromotionDecision::Pass`].
    pub fn admit_profile(
        &self,
        authority: &EvidenceGraph,
        candidate: &PromotionCandidate,
        profile: &RequiredEvidenceProfile,
        blockers: &PromotionBlockers,
    ) -> Result<VerifiedPromotion, PromotionDecision> {
        match self.evaluate(authority, candidate, profile, blockers) {
            PromotionDecision::Pass { promotion } => Ok(*promotion),
            refusal => Err(refusal),
        }
    }

    fn check_profile_record(
        &self,
        authority: &EvidenceGraph,
        candidate: &PromotionCandidate,
        kind: PromotionEvidenceKind,
        evidence_id: &EvidenceId,
    ) -> Result<(), Box<PromotionDecision>> {
        let stale = |refusal: PromotionRefusal| {
            Err(Box::new(PromotionDecision::StaleIdentity {
                evidence_id: evidence_id.clone(),
                refusal: Box::new(refusal),
            }))
        };
        let Some(record) = authority.record(evidence_id) else {
            return stale(PromotionRefusal::UnknownEvidence {
                evidence_id: evidence_id.clone(),
            });
        };
        match authority.completion_support(evidence_id) {
            CompletionSupport::Supported { .. } => {}
            CompletionSupport::Refused { refusal } => {
                let translated = refusal_from_completion(&refusal.evidence_id, refusal.kind);
                return match translated {
                    PromotionRefusal::FailedValidation { .. }
                    | PromotionRefusal::NotReproducible
                    | PromotionRefusal::ModelAuthored { .. } => {
                        Err(Box::new(PromotionDecision::FailedValidation {
                            evidence_id: evidence_id.clone(),
                            refusal: Box::new(translated),
                        }))
                    }
                    other => stale(other),
                };
            }
        }
        if record.preview_revision_id.as_ref() != Some(&candidate.preview_revision_id) {
            return stale(PromotionRefusal::PreviewRevisionMismatch {
                expected: candidate.preview_revision_id.clone(),
                actual: record.preview_revision_id.clone(),
            });
        }
        if record.checkpoint_id.as_ref() != Some(&candidate.checkpoint_id) {
            return stale(PromotionRefusal::CheckpointMismatch {
                expected: candidate.checkpoint_id.clone(),
                actual: record.checkpoint_id.clone(),
            });
        }
        if record.device_identity.as_deref() != Some(candidate.device_id.as_str()) {
            return stale(PromotionRefusal::DeviceIdentityMismatch {
                expected: candidate.device_id.clone(),
                actual: record.device_identity.clone(),
            });
        }
        if record.session_id != candidate.emulator_session_id {
            return stale(PromotionRefusal::EmulatorSessionMismatch {
                expected: candidate.emulator_session_id.clone(),
                actual: record.session_id.clone(),
            });
        }
        if let Some(expected) = &candidate.project_revision_id
            && &record.project_revision != expected
        {
            return stale(PromotionRefusal::ProjectRevisionMismatch {
                expected: expected.clone(),
                actual: Some(record.project_revision.clone()),
            });
        }
        if kind == PromotionEvidenceKind::BuildAndArtifactHash
            && let Some(expected) = &candidate.artifact_fingerprint
            && !record.artifact_references.iter().any(|r| r == expected)
        {
            return stale(PromotionRefusal::ArtifactBindingMismatch {
                expected: expected.clone(),
                actual: record.artifact_references.clone(),
            });
        }
        Ok(())
    }
}

/// One required category of the preview promotion evidence profile
/// (TA §73.5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PromotionEvidenceKind {
    /// Source revision and generated asset/branding identity match the
    /// checkpoint.
    SourceAndAssetIdentity,
    /// The build and artifact hash are valid.
    BuildAndArtifactHash,
    /// Installation and launch succeeded on the identified emulator session.
    InstallAndLaunch,
    /// Required synthetic interactions and declared tests passed.
    InteractionsAndTests,
    /// Required visual, accessibility, and diagnostic checks passed.
    VisualAccessibilityDiagnostics,
}

impl PromotionEvidenceKind {
    /// Every profile category, in canonical evaluation order.
    pub const ALL: [Self; 5] = [
        Self::SourceAndAssetIdentity,
        Self::BuildAndArtifactHash,
        Self::InstallAndLaunch,
        Self::InteractionsAndTests,
        Self::VisualAccessibilityDiagnostics,
    ];

    /// The stable token for this category.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SourceAndAssetIdentity => "SOURCE_AND_ASSET_IDENTITY",
            Self::BuildAndArtifactHash => "BUILD_AND_ARTIFACT_HASH",
            Self::InstallAndLaunch => "INSTALL_AND_LAUNCH",
            Self::InteractionsAndTests => "INTERACTIONS_AND_TESTS",
            Self::VisualAccessibilityDiagnostics => "VISUAL_ACCESSIBILITY_DIAGNOSTICS",
        }
    }
}

/// The complete required evidence profile a candidate must satisfy before it
/// may replace the last-known-good preview (TA §73.5.1).
///
/// Each slot holds the evidence records required for one category. An empty
/// slot means the profile is incomplete and the gate reports
/// [`PromotionDecision::MissingEvidence`] rather than promoting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RequiredEvidenceProfile {
    /// Source and asset identity records.
    pub source_and_asset_identity: Vec<EvidenceId>,
    /// Build and artifact hash records.
    pub build_and_artifact_hash: Vec<EvidenceId>,
    /// Install and launch records.
    pub install_and_launch: Vec<EvidenceId>,
    /// Synthetic interaction and declared test records.
    pub interactions_and_tests: Vec<EvidenceId>,
    /// Visual, accessibility, and diagnostic records.
    pub visual_accessibility_diagnostics: Vec<EvidenceId>,
}

impl RequiredEvidenceProfile {
    /// The evidence ids required for one category.
    #[must_use]
    pub fn slot(&self, kind: PromotionEvidenceKind) -> &[EvidenceId] {
        match kind {
            PromotionEvidenceKind::SourceAndAssetIdentity => &self.source_and_asset_identity,
            PromotionEvidenceKind::BuildAndArtifactHash => &self.build_and_artifact_hash,
            PromotionEvidenceKind::InstallAndLaunch => &self.install_and_launch,
            PromotionEvidenceKind::InteractionsAndTests => &self.interactions_and_tests,
            PromotionEvidenceKind::VisualAccessibilityDiagnostics => {
                &self.visual_accessibility_diagnostics
            }
        }
    }

    /// Add one required record to a category.
    pub fn require(&mut self, kind: PromotionEvidenceKind, evidence_id: EvidenceId) {
        match kind {
            PromotionEvidenceKind::SourceAndAssetIdentity => {
                self.source_and_asset_identity.push(evidence_id);
            }
            PromotionEvidenceKind::BuildAndArtifactHash => {
                self.build_and_artifact_hash.push(evidence_id);
            }
            PromotionEvidenceKind::InstallAndLaunch => {
                self.install_and_launch.push(evidence_id);
            }
            PromotionEvidenceKind::InteractionsAndTests => {
                self.interactions_and_tests.push(evidence_id);
            }
            PromotionEvidenceKind::VisualAccessibilityDiagnostics => {
                self.visual_accessibility_diagnostics.push(evidence_id);
            }
        }
    }

    /// Whether every category requires at least one record.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        PromotionEvidenceKind::ALL
            .iter()
            .all(|kind| !self.slot(*kind).is_empty())
    }
}

/// External conditions the gate reports instead of promoting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromotionBlockers {
    /// A policy condition that blocks promotion, with its reason.
    pub policy_blocked: Option<String>,
    /// An unavailable environment that blocks promotion, with its reason.
    pub environment_unavailable: Option<String>,
}

impl PromotionBlockers {
    /// Record a policy block.
    #[must_use]
    pub fn with_policy_block(mut self, reason: impl Into<String>) -> Self {
        self.policy_blocked = Some(reason.into());
        self
    }

    /// Record an unavailable environment.
    #[must_use]
    pub fn with_environment_unavailable(mut self, reason: impl Into<String>) -> Self {
        self.environment_unavailable = Some(reason.into());
        self
    }
}

/// The typed result of evaluating the complete promotion profile.
///
/// The tokens are the ones TA §73.5.1 names: `PASS`, `MISSING_EVIDENCE`,
/// `STALE_IDENTITY`, `FAILED_VALIDATION`, `POLICY_BLOCKED`, and
/// `ENVIRONMENT_UNAVAILABLE`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromotionDecision {
    /// Every required record was admitted; the promotion token is proof.
    Pass {
        /// The admitted promotion.
        promotion: Box<VerifiedPromotion>,
    },
    /// The profile is incomplete or the candidate identity is incomplete.
    MissingEvidence {
        /// The category that is missing, when one category is at fault.
        kind: Option<PromotionEvidenceKind>,
        /// The records that were required but absent, when known.
        evidence_ids: Vec<EvidenceId>,
    },
    /// Required evidence is unknown, superseded, stale, invalidated, or
    /// mismatched against the candidate identity.
    StaleIdentity {
        /// The evidence that failed.
        evidence_id: EvidenceId,
        /// The typed refusal.
        refusal: Box<PromotionRefusal>,
    },
    /// Required evidence is non-passing, not reproducible, or model-authored.
    FailedValidation {
        /// The evidence that failed.
        evidence_id: EvidenceId,
        /// The typed refusal.
        refusal: Box<PromotionRefusal>,
    },
    /// A policy condition blocks promotion.
    PolicyBlocked {
        /// The recorded reason.
        reason: String,
    },
    /// The environment required for promotion is unavailable.
    EnvironmentUnavailable {
        /// The recorded reason.
        reason: String,
    },
}

impl PromotionDecision {
    /// The canonical TA §73.5.1 token for this decision.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Pass { .. } => "PASS",
            Self::MissingEvidence { .. } => "MISSING_EVIDENCE",
            Self::StaleIdentity { .. } => "STALE_IDENTITY",
            Self::FailedValidation { .. } => "FAILED_VALIDATION",
            Self::PolicyBlocked { .. } => "POLICY_BLOCKED",
            Self::EnvironmentUnavailable { .. } => "ENVIRONMENT_UNAVAILABLE",
        }
    }

    /// Whether the decision promoted the candidate.
    #[must_use]
    pub fn is_pass(&self) -> bool {
        matches!(self, Self::Pass { .. })
    }
}

/// Translate the evidence authority's completion refusal into the gate's.
fn refusal_from_completion(
    evidence_id: &EvidenceId,
    kind: CompletionRefusalKind,
) -> PromotionRefusal {
    match kind {
        CompletionRefusalKind::UnknownEvidence => PromotionRefusal::UnknownEvidence {
            evidence_id: evidence_id.clone(),
        },
        CompletionRefusalKind::Superseded { superseded_by } => {
            PromotionRefusal::Superseded { superseded_by }
        }
        CompletionRefusalKind::Stale { reason } => PromotionRefusal::Stale {
            reason: reason.map(Box::new),
        },
        CompletionRefusalKind::Invalidated { reason } => PromotionRefusal::Invalidated {
            reason: reason.map(Box::new),
        },
        CompletionRefusalKind::NonPassingResult { result } => {
            PromotionRefusal::FailedValidation { result }
        }
        CompletionRefusalKind::NotReproducible => PromotionRefusal::NotReproducible,
        CompletionRefusalKind::ModelAuthored { provenance } => {
            PromotionRefusal::ModelAuthored { provenance }
        }
    }
}

#[cfg(test)]
mod tests {
    use nirman_domain::ids::{ArtifactId, CheckpointId, EvidenceId, PreviewId, TaskId};
    use nirman_evidence::{
        CommandOrSource, DependencyType, EvidenceCaptureContext, EvidenceDependency,
        EvidenceDependencyId, EvidenceGraph, EvidenceProvenance, EvidenceRecord, EvidenceResult,
        EvidenceType, InvalidationReason, ReproducibilityStatus,
    };

    use super::{
        PreviewPromotionGate, PromotionBlockers, PromotionCandidate, PromotionDecision,
        PromotionEvidenceKind, PromotionRefusal, RequiredEvidenceProfile,
    };

    fn record() -> EvidenceRecord {
        let mut record = EvidenceRecord::from_observation(
            EvidenceId::new("evidence-1"),
            TaskId::new("task-1"),
            "node-1",
            EvidenceType::DeviceResult,
            CommandOrSource::command("adb shell am instrument"),
            EvidenceResult::Passed,
            EvidenceCaptureContext::new(
                "event-1",
                "operation-1",
                "emulator-session-1",
                "project-rev-1",
                "policy-1",
                "inputs-hash-1",
            ),
        )
        .expect("a real observation captures");
        record.checkpoint_id = Some(CheckpointId::new("checkpoint-1"));
        record.preview_revision_id = Some(PreviewId::new("preview-rev-1"));
        record.device_identity = Some("emulator-1".to_owned());
        record.toolchain_lock_id = Some("toolchain-1".to_owned());
        record.environment_identity_id = Some("environment-1".to_owned());
        record.validation_policy_version = "policy-1".to_owned();
        record.reproducibility_status = ReproducibilityStatus::RebuildMatched;
        record
    }

    fn candidate() -> PromotionCandidate {
        PromotionCandidate::new(
            PreviewId::new("preview-rev-1"),
            CheckpointId::new("checkpoint-1"),
            "emulator-1",
            "emulator-session-1",
        )
    }

    fn authority(record: &EvidenceRecord) -> EvidenceGraph {
        let mut graph = EvidenceGraph::new();
        graph.insert(record.clone()).expect("record inserts");
        graph
    }

    #[test]
    fn current_observed_passed_evidence_promotes() {
        let record = record();
        let graph = authority(&record);
        let promotion = PreviewPromotionGate
            .admit(&record, &graph, &candidate())
            .expect("current observed passing evidence admits");
        assert_eq!(promotion.preview_revision_id(), "preview-rev-1");
        assert_eq!(promotion.evidence_id(), &EvidenceId::new("evidence-1"));
        assert_eq!(
            promotion.checkpoint_id(),
            &CheckpointId::new("checkpoint-1")
        );
        assert_eq!(promotion.device_id(), "emulator-1");
        assert_eq!(promotion.emulator_session_id(), "emulator-session-1");
    }

    #[test]
    fn stale_evidence_is_refused() {
        let record = record();
        let dependency_id = EvidenceDependencyId::new("dependency-1");
        let mut dependency = EvidenceDependency::new(
            dependency_id.clone(),
            record.evidence_id.clone(),
            DependencyType::Source,
            "source-rev-1",
            "event-1",
        );
        dependency.invalidation_reason = Some(InvalidationReason::explicit("source changed"));
        let mut graph = EvidenceGraph::new();
        graph
            .add_dependency(dependency)
            .expect("dependency registers");
        let mut dependent = record;
        dependent.dependency_ids = vec![dependency_id];
        graph.insert(dependent.clone()).expect("record inserts");

        assert!(matches!(
            PreviewPromotionGate.admit(&dependent, &graph, &candidate()),
            Err(PromotionRefusal::Stale { .. })
        ));
    }

    #[test]
    fn invalidated_evidence_is_refused() {
        let record = record();
        let mut graph = authority(&record);
        graph.invalidate_evidence(&record.evidence_id, "event-2", "explicit");

        assert!(matches!(
            PreviewPromotionGate.admit(&record, &graph, &candidate()),
            Err(PromotionRefusal::Invalidated { .. })
        ));
    }

    #[test]
    fn superseded_evidence_is_refused() {
        let record = record();
        let mut graph = authority(&record);
        let mut newer = record.clone();
        newer.evidence_id = EvidenceId::new("evidence-2");
        newer.supersedes = Some(record.evidence_id.clone());
        graph.insert(newer).expect("newer record inserts");
        let superseded = graph
            .record(&record.evidence_id)
            .expect("the superseded record remains recorded")
            .clone();

        assert!(matches!(
            PreviewPromotionGate.admit(&superseded, &graph, &candidate()),
            Err(PromotionRefusal::Superseded { .. })
        ));
    }

    #[test]
    fn non_passing_result_is_refused() {
        let mut failed = record();
        failed.result = EvidenceResult::Failed;
        let graph = authority(&failed);

        assert!(matches!(
            PreviewPromotionGate.admit(&failed, &graph, &candidate()),
            Err(PromotionRefusal::FailedValidation {
                result: EvidenceResult::Failed
            })
        ));
    }

    #[test]
    fn non_reproducible_evidence_is_refused() {
        let mut record = record();
        record.reproducibility_status = ReproducibilityStatus::NotReproducible;
        let graph = authority(&record);

        assert!(matches!(
            PreviewPromotionGate.admit(&record, &graph, &candidate()),
            Err(PromotionRefusal::NotReproducible)
        ));
    }

    #[test]
    fn model_authored_evidence_is_refused() {
        let record = record();
        let mut graph = EvidenceGraph::new();
        graph
            .insert_with_provenance(record.clone(), EvidenceProvenance::ModelAuthored)
            .expect("the claim is stored");

        assert!(matches!(
            PreviewPromotionGate.admit(&record, &graph, &candidate()),
            Err(PromotionRefusal::ModelAuthored {
                provenance: EvidenceProvenance::ModelAuthored
            })
        ));
    }

    #[test]
    fn unrecorded_evidence_is_refused() {
        let record = record();
        let graph = EvidenceGraph::new();

        assert!(matches!(
            PreviewPromotionGate.admit(&record, &graph, &candidate()),
            Err(PromotionRefusal::UnknownEvidence { .. })
        ));
    }

    #[test]
    fn a_record_that_differs_from_the_authority_copy_is_refused() {
        let record = record();
        let graph = authority(&record);
        let mut altered = record.clone();
        altered.output_path = Some("forged-output".to_owned());

        assert!(matches!(
            PreviewPromotionGate.admit(&altered, &graph, &candidate()),
            Err(PromotionRefusal::RecordMismatch { .. })
        ));
    }

    #[test]
    fn mismatched_preview_revision_is_refused() {
        let record = record();
        let graph = authority(&record);
        let wrong = PromotionCandidate {
            preview_revision_id: PreviewId::new("preview-rev-2"),
            ..candidate()
        };

        assert!(matches!(
            PreviewPromotionGate.admit(&record, &graph, &wrong),
            Err(PromotionRefusal::PreviewRevisionMismatch { .. })
        ));
    }

    #[test]
    fn mismatched_checkpoint_is_refused() {
        let record = record();
        let graph = authority(&record);
        let wrong = PromotionCandidate {
            checkpoint_id: CheckpointId::new("checkpoint-2"),
            ..candidate()
        };

        assert!(matches!(
            PreviewPromotionGate.admit(&record, &graph, &wrong),
            Err(PromotionRefusal::CheckpointMismatch { .. })
        ));
    }

    #[test]
    fn mismatched_device_is_refused() {
        let record = record();
        let graph = authority(&record);
        let wrong = PromotionCandidate {
            device_id: "emulator-2".to_owned(),
            ..candidate()
        };

        assert!(matches!(
            PreviewPromotionGate.admit(&record, &graph, &wrong),
            Err(PromotionRefusal::DeviceIdentityMismatch { .. })
        ));
    }

    #[test]
    fn mismatched_emulator_session_is_refused() {
        let record = record();
        let graph = authority(&record);
        let wrong = PromotionCandidate {
            emulator_session_id: "emulator-session-2".to_owned(),
            ..candidate()
        };

        assert!(matches!(
            PreviewPromotionGate.admit(&record, &graph, &wrong),
            Err(PromotionRefusal::EmulatorSessionMismatch { .. })
        ));
    }

    #[test]
    fn incomplete_candidate_is_refused() {
        let record = record();
        let graph = authority(&record);
        let mut incomplete = candidate();
        incomplete.emulator_session_id.clear();

        assert!(matches!(
            PreviewPromotionGate.admit(&record, &graph, &incomplete),
            Err(PromotionRefusal::IncompleteCandidate)
        ));
    }

    fn profile_record(evidence_id: &str, evidence_type: EvidenceType) -> EvidenceRecord {
        let mut record = EvidenceRecord::from_observation(
            EvidenceId::new(evidence_id),
            TaskId::new("task-1"),
            "node-1",
            evidence_type,
            CommandOrSource::command("observed operation"),
            EvidenceResult::Passed,
            EvidenceCaptureContext::new(
                format!("event-{evidence_id}"),
                "operation-1",
                "emulator-session-1",
                "project-rev-1",
                "policy-1",
                "inputs-hash-1",
            ),
        )
        .expect("a real observation captures");
        record.checkpoint_id = Some(CheckpointId::new("checkpoint-1"));
        record.preview_revision_id = Some(PreviewId::new("preview-rev-1"));
        record.device_identity = Some("emulator-1".to_owned());
        record.toolchain_lock_id = Some("toolchain-1".to_owned());
        record.environment_identity_id = Some("environment-1".to_owned());
        record.validation_policy_version = "policy-1".to_owned();
        record.reproducibility_status = ReproducibilityStatus::RebuildMatched;
        if evidence_type == EvidenceType::BuildArtifact {
            record.artifact_id = Some(ArtifactId::new("artifact-1"));
            record.artifact_references = vec!["artifact-1".to_owned()];
        }
        record
    }

    fn profile_candidate() -> PromotionCandidate {
        candidate()
            .with_project_revision_id("project-rev-1")
            .with_artifact_fingerprint("artifact-1")
    }

    fn complete_profile() -> RequiredEvidenceProfile {
        let mut profile = RequiredEvidenceProfile::default();
        profile.require(
            PromotionEvidenceKind::SourceAndAssetIdentity,
            EvidenceId::new("evidence-source"),
        );
        profile.require(
            PromotionEvidenceKind::BuildAndArtifactHash,
            EvidenceId::new("evidence-build"),
        );
        profile.require(
            PromotionEvidenceKind::InstallAndLaunch,
            EvidenceId::new("evidence-launch"),
        );
        profile.require(
            PromotionEvidenceKind::InteractionsAndTests,
            EvidenceId::new("evidence-tests"),
        );
        profile.require(
            PromotionEvidenceKind::VisualAccessibilityDiagnostics,
            EvidenceId::new("evidence-visual"),
        );
        profile
    }

    fn complete_authority() -> EvidenceGraph {
        let mut graph = EvidenceGraph::new();
        for (evidence_id, evidence_type) in [
            ("evidence-source", EvidenceType::CommandResult),
            ("evidence-build", EvidenceType::BuildArtifact),
            ("evidence-launch", EvidenceType::DeviceResult),
            ("evidence-tests", EvidenceType::TestReport),
            ("evidence-visual", EvidenceType::Screenshot),
        ] {
            graph
                .insert(profile_record(evidence_id, evidence_type))
                .expect("record inserts");
        }
        graph
    }

    #[test]
    fn complete_current_profile_promotes() {
        let graph = complete_authority();
        let decision = PreviewPromotionGate.evaluate(
            &graph,
            &profile_candidate(),
            &complete_profile(),
            &PromotionBlockers::default(),
        );
        assert_eq!(decision.as_str(), "PASS");
        let PromotionDecision::Pass { promotion } = decision else {
            panic!("a complete current profile promotes");
        };
        assert_eq!(promotion.evidence_ids().len(), 5);
    }

    #[test]
    fn a_missing_category_blocks_promotion() {
        let graph = complete_authority();
        let mut profile = complete_profile();
        profile.visual_accessibility_diagnostics.clear();
        let decision = PreviewPromotionGate.evaluate(
            &graph,
            &profile_candidate(),
            &profile,
            &PromotionBlockers::default(),
        );
        assert_eq!(decision.as_str(), "MISSING_EVIDENCE");
        assert!(matches!(
            decision,
            PromotionDecision::MissingEvidence {
                kind: Some(PromotionEvidenceKind::VisualAccessibilityDiagnostics),
                ..
            }
        ));
    }

    #[test]
    fn a_single_screenshot_cannot_fill_the_profile() {
        let mut graph = EvidenceGraph::new();
        graph
            .insert(profile_record("evidence-visual", EvidenceType::Screenshot))
            .expect("screenshot inserts");
        let mut profile = RequiredEvidenceProfile::default();
        profile.require(
            PromotionEvidenceKind::VisualAccessibilityDiagnostics,
            EvidenceId::new("evidence-visual"),
        );
        let decision = PreviewPromotionGate.evaluate(
            &graph,
            &profile_candidate(),
            &profile,
            &PromotionBlockers::default(),
        );
        assert_eq!(decision.as_str(), "MISSING_EVIDENCE");
        assert!(!decision.is_pass());
    }

    #[test]
    fn stale_required_evidence_reports_stale_identity() {
        let mut graph = complete_authority();
        graph.invalidate_evidence(
            &EvidenceId::new("evidence-launch"),
            "event-invalidate",
            "device lost",
        );
        let decision = PreviewPromotionGate.evaluate(
            &graph,
            &profile_candidate(),
            &complete_profile(),
            &PromotionBlockers::default(),
        );
        assert_eq!(decision.as_str(), "STALE_IDENTITY");
        assert!(matches!(decision, PromotionDecision::StaleIdentity { .. }));
    }

    #[test]
    fn model_authored_required_evidence_fails_validation() {
        let mut graph = EvidenceGraph::new();
        for (evidence_id, evidence_type) in [
            ("evidence-source", EvidenceType::CommandResult),
            ("evidence-build", EvidenceType::BuildArtifact),
            ("evidence-launch", EvidenceType::DeviceResult),
            ("evidence-tests", EvidenceType::TestReport),
        ] {
            graph
                .insert(profile_record(evidence_id, evidence_type))
                .expect("record inserts");
        }
        graph
            .insert_with_provenance(
                profile_record("evidence-visual", EvidenceType::Screenshot),
                EvidenceProvenance::ModelAuthored,
            )
            .expect("the claim is stored");
        let decision = PreviewPromotionGate.evaluate(
            &graph,
            &profile_candidate(),
            &complete_profile(),
            &PromotionBlockers::default(),
        );
        assert_eq!(decision.as_str(), "FAILED_VALIDATION");
        assert!(matches!(
            decision,
            PromotionDecision::FailedValidation { .. }
        ));
    }

    #[test]
    fn build_evidence_must_bind_the_candidate_artifact() {
        let mut graph = EvidenceGraph::new();
        for (evidence_id, evidence_type) in [
            ("evidence-source", EvidenceType::CommandResult),
            ("evidence-launch", EvidenceType::DeviceResult),
            ("evidence-tests", EvidenceType::TestReport),
            ("evidence-visual", EvidenceType::Screenshot),
        ] {
            graph
                .insert(profile_record(evidence_id, evidence_type))
                .expect("record inserts");
        }
        let mut build = profile_record("evidence-build", EvidenceType::BuildArtifact);
        build.artifact_references = vec!["artifact-other".to_owned()];
        graph.insert(build).expect("record inserts");

        let decision = PreviewPromotionGate.evaluate(
            &graph,
            &profile_candidate(),
            &complete_profile(),
            &PromotionBlockers::default(),
        );
        assert_eq!(decision.as_str(), "STALE_IDENTITY");
        assert!(matches!(
            decision,
            PromotionDecision::StaleIdentity { refusal, .. }
                if matches!(*refusal, PromotionRefusal::ArtifactBindingMismatch { .. })
        ));
    }

    #[test]
    fn policy_and_environment_blockers_take_precedence() {
        let graph = complete_authority();
        let policy = PreviewPromotionGate.evaluate(
            &graph,
            &profile_candidate(),
            &complete_profile(),
            &PromotionBlockers::default().with_policy_block("signing policy denied"),
        );
        assert_eq!(policy.as_str(), "POLICY_BLOCKED");

        let environment = PreviewPromotionGate.evaluate(
            &graph,
            &profile_candidate(),
            &complete_profile(),
            &PromotionBlockers::default().with_environment_unavailable("no emulator slot"),
        );
        assert_eq!(environment.as_str(), "ENVIRONMENT_UNAVAILABLE");
    }
}
