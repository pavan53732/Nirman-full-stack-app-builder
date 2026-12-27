//! Skill admission and invocation gate (BS §73, §79.7, TA §19.1).
//!
//! Every skill invocation routes through [`nirman_skills::SkillSelector::select`]
//! against the active [`SkillLedger`] and [`EnvironmentCapabilityRecord`],
//! enforcing:
//! - package scan completion, trust admission, enablement, and revocation state;
//! - parent capability/permission ceiling (requested permissions outside
//!   `parent_granted_permissions` are blocked);
//! - durable recording of both `skill.admission.decided` and `skill.invoked`
//!   events in the SQLite execution ledger.

use std::collections::BTreeSet;

use nirman_control_plane::{Ledger, LedgerError, SkillEvent};
use nirman_skills::{
    EnvironmentCapabilityRecord, PolicyOutcome, SkillAdmission, SkillInvocationError,
    SkillInvocationRecord, SkillLedger, SkillLedgerError, SkillRegistryError,
    SkillSelectionRequest, SkillSelector, SkillsRegistry, UntrustedInstructions,
};
use serde_json::json;

/// Why a skill could not be admitted or invoked.
#[derive(Debug)]
pub enum SkillGateError {
    /// The skill failed admission (revoked, unscanned, disabled, missing
    /// capability, not found, or exceeded the parent permission ceiling).
    Denied(SkillAdmission),
    /// The skill ledger rejected recording the admission or invocation.
    SkillLedger(SkillLedgerError),
    /// The skill's instruction body could not be read.
    Registry(SkillRegistryError),
    /// The invocation state machine refused to begin.
    Invocation(SkillInvocationError),
    /// The durable SQLite ledger failed to record the decision.
    Ledger(LedgerError),
}

impl From<SkillLedgerError> for SkillGateError {
    fn from(error: SkillLedgerError) -> Self {
        Self::SkillLedger(error)
    }
}

impl From<SkillRegistryError> for SkillGateError {
    fn from(error: SkillRegistryError) -> Self {
        Self::Registry(error)
    }
}

impl From<SkillInvocationError> for SkillGateError {
    fn from(error: SkillInvocationError) -> Self {
        Self::Invocation(error)
    }
}

impl From<LedgerError> for SkillGateError {
    fn from(error: LedgerError) -> Self {
        Self::Ledger(error)
    }
}

impl std::fmt::Display for SkillGateError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Denied(admission) => write!(
                formatter,
                "skill '{}' denied ({}): {}",
                admission.skill_id,
                admission.decision.as_str(),
                admission.decision_reason
            ),
            Self::SkillLedger(error) => write!(formatter, "skill ledger error: {error}"),
            Self::Registry(error) => write!(formatter, "skill registry error: {error}"),
            Self::Invocation(error) => write!(formatter, "skill invocation error: {error}"),
            Self::Ledger(error) => write!(formatter, "ledger error: {error}"),
        }
    }
}

impl std::error::Error for SkillGateError {}

/// An admitted skill invocation with its pinned record and untrusted
/// instruction text.
#[derive(Debug)]
pub struct AdmittedSkillInvocation {
    /// The durable admission decision.
    pub admission: SkillAdmission,
    /// The durable invocation record pinning the admitted version.
    pub invocation: SkillInvocationRecord,
    /// Instruction text wrapped as untrusted data for model context only.
    pub instructions: UntrustedInstructions,
}

/// Admit and begin a skill invocation through [`SkillSelector::select`],
/// recording the admission decision and (when admitted) the invocation durably
/// in both [`SkillLedger`] and [`Ledger`].
#[allow(clippy::too_many_arguments)]
pub fn admit_and_invoke_skill(
    ledger: &Ledger,
    project_id: &str,
    task_id: &str,
    session_id: &str,
    worker_id: &str,
    project_revision: &str,
    registry: &SkillsRegistry,
    skill_ledger: &mut SkillLedger,
    environment: &EnvironmentCapabilityRecord,
    parent_granted_permissions: &BTreeSet<String>,
    skill_id: &str,
    now_iso: &str,
) -> Result<AdmittedSkillInvocation, SkillGateError> {
    let admission_id = ledger.next_skill_admission_id(project_id)?;
    let request = SkillSelectionRequest::new(&admission_id, skill_id, session_id, task_id, now_iso)
        .with_policy(format!("policy-{admission_id}"), PolicyOutcome::Allow)
        .with_granted_permissions(parent_granted_permissions.iter().cloned());

    let admission = SkillSelector::select(registry, skill_ledger, environment, &request);
    // The SQLite execution ledger is the sole authoritative durable store of
    // the decision (TA §19.1, §57.5): the `skill_admissions` row and its
    // `skill.admission.decided` event commit in one transaction. The JSON
    // `SkillLedger` is only a derived projection and is updated after that
    // commit succeeds, so a failed write leaves no phantom projection entry
    // and a durable row never exists without its event.
    ledger.record_skill_admission(
        project_id,
        &serde_json::to_value(&admission).map_err(|error| {
            SkillGateError::Ledger(LedgerError::InvalidSkillRecord(error.to_string()))
        })?,
        &SkillEvent {
            event_type: "skill.admission.decided",
            task_id: Some(task_id),
            payload: json!({
                "admissionId": admission.admission_id,
                "skillId": admission.skill_id,
                "skillVersion": admission.skill_version,
                "sessionId": admission.session_id,
                "taskId": admission.task_id,
                "decision": admission.decision.as_str(),
                "decisionReason": admission.decision_reason,
                "scanStatus": admission.scan_status,
                "trustStatus": admission.trust_status,
                "environmentFingerprint": admission.environment_fingerprint,
                "decidedAt": admission.decided_at,
            }),
        },
    )?;
    skill_ledger.record_admission(admission.clone())?;

    if !admission.is_admitted() {
        return Err(SkillGateError::Denied(admission));
    }

    let skill = registry
        .get(skill_id)
        .ok_or_else(|| SkillGateError::Denied(admission.clone()))?;
    let instructions = skill.read_instructions()?;

    let invocation_id = ledger.next_skill_invocation_id(project_id)?;
    let invocation = SkillInvocationRecord::begin(
        invocation_id,
        &admission,
        worker_id,
        project_revision,
        None,
        now_iso,
    )?;
    // The authoritative `skill_invocation_records` row and its `skill.invoked`
    // event commit in one SQLite transaction before the JSON projection is
    // updated (TA §19.1, §57.5).
    ledger.record_skill_invocation(
        project_id,
        &serde_json::to_value(&invocation).map_err(|error| {
            SkillGateError::Ledger(LedgerError::InvalidSkillRecord(error.to_string()))
        })?,
        &SkillEvent {
            event_type: "skill.invoked",
            task_id: Some(task_id),
            payload: json!({
                "invocationId": invocation.invocation_id,
                "admissionId": invocation.admission_id,
                "skillId": invocation.skill_id,
                "skillVersion": invocation.skill_version,
                "workerId": invocation.worker_id,
                "projectRevision": invocation.project_revision,
                "environmentFingerprint": invocation.environment_fingerprint,
                "startedAt": invocation.started_at,
            }),
        },
    )?;
    skill_ledger.record_invocation(invocation.clone())?;

    Ok(AdmittedSkillInvocation {
        admission,
        invocation,
        instructions,
    })
}

/// Invalidate every pending skill invocation of one task through the
/// authoritative path (TA §19.1).
///
/// The SQLite ledger decides: [`Ledger::invalidate_skill_invocations`] updates
/// only pending `skill_invocation_records` rows and appends its
/// `skill.invocations.invalidated` event in one transaction. The JSON
/// [`SkillLedger`] is a derived projection and is only mirrored after the
/// authoritative commit succeeds, so a failed invalidation changes nothing.
pub fn invalidate_task_skill_invocations(
    ledger: &Ledger,
    projection: &mut SkillLedger,
    project_id: &str,
    task_id: &str,
    cause: &str,
) -> Result<usize, SkillGateError> {
    let invalidated = ledger.invalidate_skill_invocations(project_id, task_id, cause)?;
    projection.project_invalidation(task_id, cause);
    Ok(invalidated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_skills::{AdmissionDecision, CapabilityState, SkillPackage};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct Fixture {
        root: PathBuf,
        ledger: Ledger,
        registry: SkillsRegistry,
        skill_ledger: SkillLedger,
        environment: EnvironmentCapabilityRecord,
    }

    impl Fixture {
        fn new(label: &str, permission_requests: &[&str], trust_status: &str) -> Self {
            let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
            let root = std::env::temp_dir().join(format!(
                "nirman-skill-admission-{label}-{}-{unique}",
                std::process::id()
            ));
            let skill_dir = root.join("skills").join("android").join("demo-skill");
            fs::create_dir_all(&skill_dir).expect("skill dir");
            let perms_json = serde_json::to_string(permission_requests).expect("perms");
            let manifest = format!(
                r#"{{
  "skillId": "demo-skill",
  "name": "Demo Skill",
  "description": "Tests skill admission",
  "version": "1.0.0",
  "scope": "built_in",
  "compatibleWorkerRoles": ["IMPLEMENTER"],
  "triggerConditions": ["manual"],
  "requiredTools": ["fs.read"],
  "requiredCapabilities": ["HOST_TOOL_OBSERVATION"],
  "conditionalCapabilities": {{}},
  "permissionRequests": {perms_json},
  "inputSchema": null,
  "outputSchema": null,
  "sourcePath": "SKILL.md"
}}"#
            );
            fs::write(skill_dir.join("skill.json"), manifest).expect("manifest");
            fs::write(
                skill_dir.join("SKILL.md"),
                "# Demo Skill\n\nFollow the instructions.\n",
            )
            .expect("instructions");

            let ledger = Ledger::open_in_memory().expect("ledger");
            ledger
                .create_task("proj-1", "task-1", "invoke skill")
                .expect("task");

            let registry = SkillsRegistry::discover(root.join("skills")).expect("discover");
            let skill = registry.get("demo-skill").expect("registered");
            let mut package = SkillPackage::from_registered(skill, "2026-12-26T00:00:00Z");
            package.scan_status = SkillPackage::SCAN_COMPLETED.to_owned();
            package.trust_status = trust_status.to_owned();
            package.enabled = true;

            let mut skill_ledger = SkillLedger::new();
            skill_ledger.install(package);
            skill_ledger
                .activate("demo-skill", "1.0.0")
                .expect("activate");

            let mut environment = EnvironmentCapabilityRecord {
                environment_id: "env-1".to_owned(),
                host_platform: "windows".to_owned(),
                host_architecture: "X64".to_owned(),
                target_platform: "android".to_owned(),
                environment_fingerprint: "fp-1".to_owned(),
                ..EnvironmentCapabilityRecord::default()
            };
            environment.capability_results.insert(
                "HOST_TOOL_OBSERVATION".to_owned(),
                CapabilityState::Available,
            );

            Self {
                root,
                ledger,
                registry,
                skill_ledger,
                environment,
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn revoked_skill_is_denied_and_recorded_durably() {
        let mut fixture = Fixture::new("revoked", &["workspace:read"], "REVOKED");
        let ceiling: BTreeSet<String> = ["workspace:read".to_owned()].into_iter().collect();

        let err = admit_and_invoke_skill(
            &fixture.ledger,
            "proj-1",
            "task-1",
            "session-1",
            "worker-1",
            "rev-1",
            &fixture.registry,
            &mut fixture.skill_ledger,
            &fixture.environment,
            &ceiling,
            "demo-skill",
            "2026-12-26T00:01:00Z",
        )
        .expect_err("revoked skill must be denied");

        match err {
            SkillGateError::Denied(admission) => {
                assert_eq!(admission.decision, AdmissionDecision::NotInvocable);
                assert_eq!(admission.trust_status, "REVOKED");
            }
            other => panic!("unexpected error: {other}"),
        }

        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        assert!(
            events
                .iter()
                .any(|e| e.event_type == "skill.admission.decided"
                    && e.payload["decision"] == "NOT_INVOCABLE")
        );
        assert!(!events.iter().any(|e| e.event_type == "skill.invoked"));

        // The refused decision is a durable `skill_admissions` row, and no
        // `skill_invocation_records` row exists for it (TA §19.1, §57.5).
        let admissions = fixture
            .ledger
            .skill_admissions("proj-1", "task-1")
            .expect("admissions");
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0]["decision"], "NOT_INVOCABLE");
        assert!(
            fixture
                .ledger
                .skill_invocations("proj-1", "task-1")
                .expect("invocations")
                .is_empty()
        );
    }

    #[test]
    fn expanded_permission_skill_is_denied() {
        let mut fixture = Fixture::new(
            "over-perm",
            &["workspace:read", "network:external"],
            SkillPackage::TRUST_ADMITTED,
        );
        let ceiling: BTreeSet<String> = ["workspace:read".to_owned()].into_iter().collect();

        let err = admit_and_invoke_skill(
            &fixture.ledger,
            "proj-1",
            "task-1",
            "session-1",
            "worker-1",
            "rev-1",
            &fixture.registry,
            &mut fixture.skill_ledger,
            &fixture.environment,
            &ceiling,
            "demo-skill",
            "2026-12-26T00:01:00Z",
        )
        .expect_err("over-permission skill must be denied");

        match err {
            SkillGateError::Denied(admission) => {
                assert_eq!(admission.decision, AdmissionDecision::Blocked);
            }
            other => panic!("unexpected error: {other}"),
        }

        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        assert!(events.iter().any(
            |e| e.event_type == "skill.admission.decided" && e.payload["decision"] == "BLOCKED"
        ));
        assert!(!events.iter().any(|e| e.event_type == "skill.invoked"));
    }

    #[test]
    fn admitted_skill_is_allowed_and_recorded_durably() {
        let mut fixture = Fixture::new(
            "admitted",
            &["workspace:read"],
            SkillPackage::TRUST_ADMITTED,
        );
        let ceiling: BTreeSet<String> = ["workspace:read".to_owned()].into_iter().collect();

        let handle = admit_and_invoke_skill(
            &fixture.ledger,
            "proj-1",
            "task-1",
            "session-1",
            "worker-1",
            "rev-1",
            &fixture.registry,
            &mut fixture.skill_ledger,
            &fixture.environment,
            &ceiling,
            "demo-skill",
            "2026-12-26T00:01:00Z",
        )
        .expect("admitted skill must succeed");

        assert_eq!(handle.admission.decision, AdmissionDecision::Admitted);
        assert_eq!(handle.invocation.skill_id, "demo-skill");
        assert!(handle.instructions.as_str().contains("Demo Skill"));

        // Both records are durable ledger rows, not only events (TA §19.1).
        let admissions = fixture
            .ledger
            .skill_admissions("proj-1", "task-1")
            .expect("admissions");
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0]["admissionId"], handle.admission.admission_id);
        assert_eq!(admissions[0]["decision"], "ADMITTED");
        let invocations = fixture
            .ledger
            .skill_invocations("proj-1", "task-1")
            .expect("invocations");
        assert_eq!(invocations.len(), 1);
        assert_eq!(
            invocations[0]["invocationId"],
            handle.invocation.invocation_id
        );
        assert_eq!(invocations[0]["skillVersion"], "1.0.0");
        assert_eq!(invocations[0]["projectRevision"], "rev-1");

        let events = fixture.ledger.events_after("proj-1", 0).expect("events");
        assert!(
            events
                .iter()
                .any(|e| e.event_type == "skill.admission.decided"
                    && e.payload["decision"] == "ADMITTED")
        );
        assert!(events.iter().any(|e| e.event_type == "skill.invoked"));
    }
}
