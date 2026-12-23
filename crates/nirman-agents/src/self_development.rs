//! Self-development contract invariants (M23; TA §25.1–§25.2; BS §28.6).
//!
//! The self-development controller, the isolated worktree, the candidate
//! build, the temporary profile, and the atomic switch are supervisor
//! machinery (`UpdateController`, TA §25.2 and §57.4). This module is the
//! pure contract check that machinery and a reviewing worker can both read:
//! it reports which of the eight TA §25.1 invariants a candidate state
//! violates. It promotes nothing and starts nothing.
//!
//! Each invariant carries the exact requirement text of the TA §25.1 table, so
//! a violation can be reported without paraphrasing the specification.

use std::fmt;

/// One of the eight self-development invariants of TA §25.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SelfDevelopmentInvariant {
    /// The running instance is unchanged until promotion.
    RunningInstanceSafety,
    /// The controller survives a UI crash or restart.
    ControlPlaneSurvival,
    /// Every self-change has a parent checkpoint and a rollback artifact.
    Reversibility,
    /// Promotion has recorded static, unit, integration, smoke, and health
    /// evidence.
    TestEvidence,
    /// The candidate has a version, manifest, checksums, and compatibility
    /// metadata.
    VersionIntegrity,
    /// Self-development cannot grant itself permissions or bypass policy.
    PermissionBoundaries,
    /// Promotion is explicit unless the user enabled trusted auto-promotion.
    UserOwnership,
    /// Active tasks are checkpointed and resumed or safely paused.
    TaskContinuity,
}

impl SelfDevelopmentInvariant {
    /// Every invariant, in the TA §25.1 table order.
    pub const ALL: [Self; 8] = [
        Self::RunningInstanceSafety,
        Self::ControlPlaneSurvival,
        Self::Reversibility,
        Self::TestEvidence,
        Self::VersionIntegrity,
        Self::PermissionBoundaries,
        Self::UserOwnership,
        Self::TaskContinuity,
    ];

    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RunningInstanceSafety => "running_instance_safety",
            Self::ControlPlaneSurvival => "control_plane_survival",
            Self::Reversibility => "reversibility",
            Self::TestEvidence => "test_evidence",
            Self::VersionIntegrity => "version_integrity",
            Self::PermissionBoundaries => "permission_boundaries",
            Self::UserOwnership => "user_ownership",
            Self::TaskContinuity => "task_continuity",
        }
    }

    /// The invariant's requirement, quoted from the TA §25.1 table.
    pub fn requirement(self) -> &'static str {
        match self {
            Self::RunningInstanceSafety => {
                "The currently running Nirman process remains unchanged until promotion"
            }
            Self::ControlPlaneSurvival => {
                "The updater/controller can survive an application UI crash or restart"
            }
            Self::Reversibility => {
                "Every self-change has a parent checkpoint and rollback artifact"
            }
            Self::TestEvidence => {
                "Promotion requires recorded static, unit, integration, smoke, and health evidence"
            }
            Self::VersionIntegrity => {
                "The candidate build has a version, manifest, checksums, and compatibility metadata"
            }
            Self::PermissionBoundaries => {
                "Self-development cannot grant itself new permissions or bypass the policy engine"
            }
            Self::UserOwnership => {
                "Promotion to the active installation is explicit unless the user enables trusted auto-promotion"
            }
            Self::TaskContinuity => {
                "Active user tasks are checkpointed and either resumed or safely paused across promotion"
            }
        }
    }
}

/// The five kinds of recorded promotion evidence of TA §25.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TestEvidenceKind {
    /// Static analysis evidence.
    Static,
    /// Unit test evidence.
    Unit,
    /// Integration test evidence.
    Integration,
    /// Smoke task evidence.
    Smoke,
    /// Health check evidence.
    Health,
}

impl TestEvidenceKind {
    /// Every kind, in the order TA §25.1 names them.
    pub const ALL: [Self; 5] = [
        Self::Static,
        Self::Unit,
        Self::Integration,
        Self::Smoke,
        Self::Health,
    ];

    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Unit => "unit",
            Self::Integration => "integration",
            Self::Smoke => "smoke",
            Self::Health => "health",
        }
    }
}

/// What a candidate state declares about the eight invariants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfDevelopmentContract {
    /// The running instance is unchanged.
    pub running_instance_unchanged: bool,
    /// The controller survives a UI crash or restart.
    pub controller_survives_ui_crash: bool,
    /// The parent checkpoint identity.
    pub parent_checkpoint_id: Option<String>,
    /// The rollback artifact identity.
    pub rollback_artifact_id: Option<String>,
    /// Recorded evidence, one per required kind.
    pub recorded_evidence: Vec<(TestEvidenceKind, String)>,
    /// The candidate version.
    pub candidate_version: Option<String>,
    /// The candidate manifest checksum.
    pub manifest_checksum: Option<String>,
    /// The candidate compatibility metadata.
    pub compatibility_metadata: Option<String>,
    /// Whether the candidate grants itself new permissions.
    pub grants_new_permissions: bool,
    /// Whether the candidate bypasses the policy engine.
    pub bypasses_policy_engine: bool,
    /// Whether the user owns the promotion decision.
    pub user_owns_promotion: bool,
    /// Whether the user enabled trusted auto-promotion.
    pub trusted_auto_promotion_enabled: bool,
    /// Active user tasks are checkpointed.
    pub active_tasks_checkpointed: bool,
    /// Active user tasks are either resumed or safely paused.
    pub active_tasks_resolved: bool,
}

/// One violated invariant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelfDevelopmentViolation {
    /// The running instance changed before promotion.
    RunningInstanceChanged,
    /// The controller cannot survive a UI crash or restart.
    ControlPlaneNotSurvivable,
    /// No parent checkpoint is declared.
    MissingParentCheckpoint,
    /// No rollback artifact is declared.
    MissingRollbackArtifact,
    /// A required evidence kind is not recorded.
    MissingTestEvidence {
        /// The missing kind.
        kind: TestEvidenceKind,
    },
    /// A required version-integrity field is missing.
    MissingVersionIntegrity {
        /// The missing field.
        field: &'static str,
    },
    /// The candidate would grant itself a permission or bypass policy.
    PermissionBoundaryBreached,
    /// Neither the user owns the promotion nor trusted auto-promotion is on.
    UserOwnershipNotEstablished,
    /// Active tasks are not checkpointed and resolved.
    TaskContinuityUnresolved,
}

impl SelfDevelopmentViolation {
    /// The invariant this violation belongs to.
    pub fn invariant(&self) -> SelfDevelopmentInvariant {
        match self {
            Self::RunningInstanceChanged => SelfDevelopmentInvariant::RunningInstanceSafety,
            Self::ControlPlaneNotSurvivable => SelfDevelopmentInvariant::ControlPlaneSurvival,
            Self::MissingParentCheckpoint | Self::MissingRollbackArtifact => {
                SelfDevelopmentInvariant::Reversibility
            }
            Self::MissingTestEvidence { .. } => SelfDevelopmentInvariant::TestEvidence,
            Self::MissingVersionIntegrity { .. } => SelfDevelopmentInvariant::VersionIntegrity,
            Self::PermissionBoundaryBreached => SelfDevelopmentInvariant::PermissionBoundaries,
            Self::UserOwnershipNotEstablished => SelfDevelopmentInvariant::UserOwnership,
            Self::TaskContinuityUnresolved => SelfDevelopmentInvariant::TaskContinuity,
        }
    }

    /// The documented token.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::RunningInstanceChanged => "running_instance_changed",
            Self::ControlPlaneNotSurvivable => "control_plane_not_survivable",
            Self::MissingParentCheckpoint => "missing_parent_checkpoint",
            Self::MissingRollbackArtifact => "missing_rollback_artifact",
            Self::MissingTestEvidence { kind } => match kind {
                TestEvidenceKind::Static => "missing_static_evidence",
                TestEvidenceKind::Unit => "missing_unit_evidence",
                TestEvidenceKind::Integration => "missing_integration_evidence",
                TestEvidenceKind::Smoke => "missing_smoke_evidence",
                TestEvidenceKind::Health => "missing_health_evidence",
            },
            Self::MissingVersionIntegrity { .. } => "missing_version_integrity",
            Self::PermissionBoundaryBreached => "permission_boundary_breached",
            Self::UserOwnershipNotEstablished => "user_ownership_not_established",
            Self::TaskContinuityUnresolved => "task_continuity_unresolved",
        }
    }
}

impl fmt::Display for SelfDevelopmentViolation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}: {}",
            self.invariant().as_str(),
            self.invariant().requirement()
        )
    }
}

fn names_something(value: &Option<String>) -> bool {
    value
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
}

impl SelfDevelopmentContract {
    /// Every violated invariant, in TA §25.1 table order.
    pub fn violations(&self) -> Vec<SelfDevelopmentViolation> {
        let mut violations = Vec::new();
        if !self.running_instance_unchanged {
            violations.push(SelfDevelopmentViolation::RunningInstanceChanged);
        }
        if !self.controller_survives_ui_crash {
            violations.push(SelfDevelopmentViolation::ControlPlaneNotSurvivable);
        }
        if !names_something(&self.parent_checkpoint_id) {
            violations.push(SelfDevelopmentViolation::MissingParentCheckpoint);
        }
        if !names_something(&self.rollback_artifact_id) {
            violations.push(SelfDevelopmentViolation::MissingRollbackArtifact);
        }
        for kind in TestEvidenceKind::ALL {
            if !self
                .recorded_evidence
                .iter()
                .any(|(recorded, evidence)| *recorded == kind && !evidence.trim().is_empty())
            {
                violations.push(SelfDevelopmentViolation::MissingTestEvidence { kind });
            }
        }
        for (field, present) in [
            ("version", names_something(&self.candidate_version)),
            ("manifest", names_something(&self.manifest_checksum)),
            (
                "compatibility",
                names_something(&self.compatibility_metadata),
            ),
        ] {
            if !present {
                violations.push(SelfDevelopmentViolation::MissingVersionIntegrity { field });
            }
        }
        if self.grants_new_permissions || self.bypasses_policy_engine {
            violations.push(SelfDevelopmentViolation::PermissionBoundaryBreached);
        }
        if !self.user_ownership_holds() {
            violations.push(SelfDevelopmentViolation::UserOwnershipNotEstablished);
        }
        if !self.active_tasks_checkpointed || !self.active_tasks_resolved {
            violations.push(SelfDevelopmentViolation::TaskContinuityUnresolved);
        }
        violations
    }

    /// Whether promotion is admissible on the documented invariants.
    ///
    /// This is a necessary check, not the promotion decision: the controller
    /// and the evidence gates decide.
    pub fn is_promotion_ready(&self) -> bool {
        self.violations().is_empty()
    }

    /// Whether the user must act before promotion.
    ///
    /// "Promotion to the active installation is explicit unless the user
    /// enables trusted auto-promotion", so a candidate in a trusted
    /// auto-promotion session does not need a fresh user action. The user
    /// ownership invariant itself is reported by [`Self::violations`] through
    /// [`SelfDevelopmentInvariant::UserOwnership`] only when the user does not
    /// own the decision and has not enabled that mode.
    pub fn promotion_requires_user_action(&self) -> bool {
        !self.trusted_auto_promotion_enabled
    }

    /// Whether the user-ownership invariant holds.
    pub fn user_ownership_holds(&self) -> bool {
        self.user_owns_promotion || self.trusted_auto_promotion_enabled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contract() -> SelfDevelopmentContract {
        SelfDevelopmentContract {
            running_instance_unchanged: true,
            controller_survives_ui_crash: true,
            parent_checkpoint_id: Some("checkpoint-1".to_owned()),
            rollback_artifact_id: Some("rollback-1".to_owned()),
            recorded_evidence: TestEvidenceKind::ALL
                .iter()
                .map(|kind| (*kind, format!("ev-{}", kind.as_str())))
                .collect(),
            candidate_version: Some("0.2.0".to_owned()),
            manifest_checksum: Some("sha256:abc".to_owned()),
            compatibility_metadata: Some("ipc-v2".to_owned()),
            grants_new_permissions: false,
            bypasses_policy_engine: false,
            user_owns_promotion: true,
            trusted_auto_promotion_enabled: false,
            active_tasks_checkpointed: true,
            active_tasks_resolved: true,
        }
    }

    #[test]
    fn a_complete_contract_has_no_violation() {
        let value = contract();
        assert_eq!(value.violations(), vec![]);
        assert!(value.is_promotion_ready());
        assert!(value.promotion_requires_user_action());
        assert!(value.user_ownership_holds());
    }

    #[test]
    fn the_eight_invariants_are_transcribed_in_order() {
        assert_eq!(SelfDevelopmentInvariant::ALL.len(), 8);
        let tokens: Vec<&str> = SelfDevelopmentInvariant::ALL
            .iter()
            .map(|invariant| invariant.as_str())
            .collect();
        assert_eq!(
            tokens,
            [
                "running_instance_safety",
                "control_plane_survival",
                "reversibility",
                "test_evidence",
                "version_integrity",
                "permission_boundaries",
                "user_ownership",
                "task_continuity"
            ]
        );
        for invariant in SelfDevelopmentInvariant::ALL {
            assert!(!invariant.requirement().is_empty());
        }
    }

    #[test]
    fn the_running_instance_must_stay_unchanged() {
        let mut value = contract();
        value.running_instance_unchanged = false;
        assert_eq!(
            value.violations(),
            vec![SelfDevelopmentViolation::RunningInstanceChanged]
        );
        assert!(!value.is_promotion_ready());
    }

    #[test]
    fn reversibility_needs_both_a_checkpoint_and_a_rollback_artifact() {
        let mut value = contract();
        value.parent_checkpoint_id = None;
        value.rollback_artifact_id = Some("  ".to_owned());
        assert_eq!(
            value.violations(),
            vec![
                SelfDevelopmentViolation::MissingParentCheckpoint,
                SelfDevelopmentViolation::MissingRollbackArtifact
            ]
        );
    }

    #[test]
    fn every_evidence_kind_is_required() {
        let mut value = contract();
        value
            .recorded_evidence
            .retain(|(kind, _)| *kind != TestEvidenceKind::Health);
        assert_eq!(
            value.violations(),
            vec![SelfDevelopmentViolation::MissingTestEvidence {
                kind: TestEvidenceKind::Health
            }]
        );

        let mut value = contract();
        value.recorded_evidence[0].1.clear();
        assert_eq!(
            value.violations(),
            vec![SelfDevelopmentViolation::MissingTestEvidence {
                kind: TestEvidenceKind::Static
            }]
        );
    }

    #[test]
    fn version_integrity_names_the_missing_field() {
        let mut value = contract();
        value.compatibility_metadata = None;
        assert_eq!(
            value.violations(),
            vec![SelfDevelopmentViolation::MissingVersionIntegrity {
                field: "compatibility"
            }]
        );
    }

    #[test]
    fn permission_boundaries_cannot_be_widened() {
        for (grants, bypasses) in [(true, false), (false, true), (true, true)] {
            let mut value = contract();
            value.grants_new_permissions = grants;
            value.bypasses_policy_engine = bypasses;
            assert_eq!(
                value.violations(),
                vec![SelfDevelopmentViolation::PermissionBoundaryBreached]
            );
        }
    }

    #[test]
    fn task_continuity_needs_a_checkpoint_and_a_resolution() {
        for (checkpointed, resolved) in [(true, false), (false, true), (false, false)] {
            let mut value = contract();
            value.active_tasks_checkpointed = checkpointed;
            value.active_tasks_resolved = resolved;
            assert_eq!(
                value.violations(),
                vec![SelfDevelopmentViolation::TaskContinuityUnresolved]
            );
        }
    }

    #[test]
    fn promotion_needs_user_ownership_or_trusted_auto_promotion() {
        let mut value = contract();
        value.user_owns_promotion = false;
        assert_eq!(
            value.violations(),
            vec![SelfDevelopmentViolation::UserOwnershipNotEstablished]
        );
        assert!(!value.user_ownership_holds());

        value.trusted_auto_promotion_enabled = true;
        assert_eq!(value.violations(), vec![]);
        assert!(value.user_ownership_holds());
    }

    #[test]
    fn trusted_auto_promotion_removes_only_the_user_action() {
        let mut value = contract();
        value.trusted_auto_promotion_enabled = true;
        value.user_owns_promotion = false;
        assert!(!value.promotion_requires_user_action());
        assert!(value.user_ownership_holds());
        // The other invariants are unchanged by the mode.
        assert!(value.is_promotion_ready());
    }

    #[test]
    fn a_violation_names_its_invariant_and_requirement() {
        let violation = SelfDevelopmentViolation::PermissionBoundaryBreached;
        assert_eq!(
            violation.invariant(),
            SelfDevelopmentInvariant::PermissionBoundaries
        );
        let text = violation.to_string();
        assert!(text.contains("permission_boundaries"));
        assert!(text.contains("bypass the policy engine"));
    }
}
