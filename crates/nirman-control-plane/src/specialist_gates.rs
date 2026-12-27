//! Specialist gate handoffs and the orchestrator's reconciliation
//! (technical architecture §76.3; milestone M110).
//!
//! A specialist gate is a *responsibility* carried by one of the canonical
//! worker roles of technical architecture §6.5. It is not an additional role
//! and it is not an additional authority: every gate names the §6.5 role that
//! carries it, so a specialist handoff dispatches through the same
//! `WorkerRegistry` taxonomy as every other task.
//!
//! What this module records is a recommendation. A handoff and its
//! reconciliation never mark a task complete, promote a preview, approve a
//! dependency, or authorize an external effect (TA §76.3). Those decisions
//! remain with `LifecycleAuthority`, `PreviewPromotionGate`, the artifact and
//! signing authorities, and `PolicyAuthority`. A handoff that carries an
//! unresolved issue is a blocking finding: it holds the affected scope until
//! the authority named by the gate's required evidence resolves it, and a
//! model statement, worker report, or UI message never substitutes for that
//! evidence (TA §76.4).

use crate::ledger::{
    Ledger, LedgerError, append_event, json_decode_error, json_encode_error, next_sequence,
};
use nirman_ipc::WorkerRole;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// One of the ten specialist gates of technical architecture §76.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecialistGate {
    /// Orchestration.
    Orchestration,
    /// Security scanning.
    SecurityScanning,
    /// Schema/type consistency.
    SchemaTypeConsistency,
    /// Diff-aware patching.
    DiffAwarePatching,
    /// Diagnostics.
    Diagnostics,
    /// Validation.
    Validation,
    /// Memory/index update.
    MemoryIndexUpdate,
    /// Release preparation.
    ReleasePreparation,
    /// Adversarial critique.
    AdversarialCritique,
    /// Integration doubles.
    IntegrationDoubles,
}

impl SpecialistGate {
    /// Every gate, in technical architecture §76.3 table order.
    pub const ALL: [Self; 10] = [
        Self::Orchestration,
        Self::SecurityScanning,
        Self::SchemaTypeConsistency,
        Self::DiffAwarePatching,
        Self::Diagnostics,
        Self::Validation,
        Self::MemoryIndexUpdate,
        Self::ReleasePreparation,
        Self::AdversarialCritique,
        Self::IntegrationDoubles,
    ];

    /// The machine-readable gate token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Orchestration => "orchestration",
            Self::SecurityScanning => "security_scanning",
            Self::SchemaTypeConsistency => "schema_type_consistency",
            Self::DiffAwarePatching => "diff_aware_patching",
            Self::Diagnostics => "diagnostics",
            Self::Validation => "validation",
            Self::MemoryIndexUpdate => "memory_index_update",
            Self::ReleasePreparation => "release_preparation",
            Self::AdversarialCritique => "adversarial_critique",
            Self::IntegrationDoubles => "integration_doubles",
        }
    }

    /// Parse a gate token. Nothing else parses.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|gate| gate.as_str() == token)
    }

    /// The specialist gate label of the technical architecture §76.3 table.
    pub fn table_name(self) -> &'static str {
        match self {
            Self::Orchestration => "Orchestration",
            Self::SecurityScanning => "Security scanning",
            Self::SchemaTypeConsistency => "Schema/type consistency",
            Self::DiffAwarePatching => "Diff-aware patching",
            Self::Diagnostics => "Diagnostics",
            Self::Validation => "Validation",
            Self::MemoryIndexUpdate => "Memory/index update",
            Self::ReleasePreparation => "Release preparation",
            Self::AdversarialCritique => "Adversarial critique",
            Self::IntegrationDoubles => "Integration doubles",
        }
    }

    /// The canonical §6.5 worker roles that may carry this gate.
    ///
    /// TA §76.3 names the role for each gate; a role listed here is the
    /// registry role of `WorkerRole`, never a new role.
    pub fn canonical_roles(self) -> &'static [WorkerRole] {
        match self {
            Self::Orchestration => &[WorkerRole::PrimaryOrchestrator],
            Self::SecurityScanning => &[WorkerRole::SecurityWorker],
            Self::SchemaTypeConsistency => &[WorkerRole::ReconciliationWorker],
            Self::DiffAwarePatching => &[
                WorkerRole::DebuggingWorker,
                WorkerRole::UiWorker,
                WorkerRole::AndroidDataAndIntegrationWorker,
            ],
            Self::Diagnostics => &[WorkerRole::DiagnosticWorker, WorkerRole::DebuggingWorker],
            Self::Validation => &[
                WorkerRole::TestAndQaWorker,
                WorkerRole::EmulatorDriverWorker,
                WorkerRole::VisualQaWorker,
            ],
            Self::MemoryIndexUpdate => &[WorkerRole::DocumentationWorker],
            Self::ReleasePreparation => &[WorkerRole::ReleaseWorker],
            Self::AdversarialCritique => &[WorkerRole::CriticWorker],
            Self::IntegrationDoubles => &[WorkerRole::IntegrationDoubleWorker],
        }
    }

    /// Whether the §6.5 role may carry this gate.
    pub fn authorizes_role(self, role: WorkerRole) -> bool {
        self.canonical_roles().contains(&role)
    }

    /// The blocking evidence or gate of the §76.3 table row.
    pub fn required_evidence(self) -> &'static str {
        match self {
            Self::Orchestration => "Authorized plan and task-graph transition",
            Self::SecurityScanning => {
                "Security and dependency evidence before commit or artifact promotion"
            }
            Self::SchemaTypeConsistency => "Schema compatibility and contract-parity result",
            Self::DiffAwarePatching => "Workspace revision, reservation, and reconciliation checks",
            Self::Diagnostics => "Failure fingerprint and evidence references",
            Self::Validation => "Independent validation and current evidence",
            Self::MemoryIndexUpdate => "Privacy classification and memory-write policy",
            Self::ReleasePreparation => {
                "PreviewPromotionGate, signing authority, and export verification"
            }
            Self::AdversarialCritique => {
                "A critique finding blocks authorization until answered with evidence"
            }
            Self::IntegrationDoubles => {
                "Double conformance evidence; IntegrationState never passes SPECIFIED on its account"
            }
        }
    }
}

/// A specialist's typed handoff for one gate.
///
/// The handoff references the `WorkerHandoff` it was submitted as
/// (`handoff_id`) and adds what the §76.3 reconciliation needs: the gate it
/// answers, the §6.5 role that answered it, the one shared contract, the
/// project revision it was grounded on, and the evidence it carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpecialistHandoff {
    /// The `WorkerHandoff` identity this specialist handoff was submitted as.
    pub handoff_id: String,
    /// Owning project.
    pub project_id: String,
    /// The task whose shared contract the handoff answers.
    pub task_id: String,
    /// The specialist gate the handoff answers.
    pub gate: SpecialistGate,
    /// The canonical §6.5 worker role registry name of the answering worker.
    pub worker_role: String,
    /// The one shared contract the orchestrator reconciles against.
    pub contract_id: String,
    /// The project revision the handoff was grounded on.
    pub project_revision: u64,
    /// Evidence references the handoff carries. A worker report without
    /// evidence references substitutes for no evidence (TA §76.4).
    pub evidence_references: Vec<String>,
    /// The recommended next action of the answering specialist.
    pub recommended_next_action: String,
    /// Issues the specialist could not resolve. A non-empty list is a
    /// blocking finding: the affected scope waits for the authority named by
    /// the gate's required evidence.
    pub unresolved_issues: Vec<String>,
}

impl SpecialistHandoff {
    /// The resolved canonical role, when the role name is in the registry.
    pub fn role(&self) -> Option<WorkerRole> {
        WorkerRole::parse(&self.worker_role)
    }

    /// Whether the handoff is a blocking finding.
    pub fn is_blocking(&self) -> bool {
        !self.unresolved_issues.is_empty()
    }
}

/// The durable record of a recorded specialist handoff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecialistHandoffRecord {
    /// The handoff.
    pub handoff: SpecialistHandoff,
    /// The ledger sequence of the `specialist.handoff_recorded` event.
    pub event_sequence: u64,
    /// Recording time, epoch seconds.
    pub recorded_at: u64,
}

/// Why a specialist handoff or reconciliation was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecialistGateDefect {
    /// A required handoff field is empty.
    MissingField {
        /// The field name.
        field: &'static str,
    },
    /// The role name is not one of the twenty-one canonical §6.5 roles.
    UnknownWorkerRole {
        /// The refused role name.
        worker_role: String,
    },
    /// The role is canonical but does not carry this gate (TA §76.3).
    RoleNotCanonicalForGate {
        /// The gate the handoff names.
        gate: SpecialistGate,
        /// The role that may not carry it.
        worker_role: String,
        /// The role the table names instead.
        expected: String,
    },
    /// The reconciliation names no project revision.
    ProjectRevisionRequired,
}

impl SpecialistGateDefect {
    /// A stable machine-readable defect code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::MissingField { .. } => "MISSING_HANDOFF_FIELD",
            Self::UnknownWorkerRole { .. } => "UNKNOWN_WORKER_ROLE",
            Self::RoleNotCanonicalForGate { .. } => "ROLE_NOT_CANONICAL_FOR_GATE",
            Self::ProjectRevisionRequired => "PROJECT_REVISION_REQUIRED",
        }
    }
}

impl fmt::Display for SpecialistGateDefect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: ", self.code())?;
        match self {
            Self::MissingField { field } => write!(formatter, "{field} is required"),
            Self::UnknownWorkerRole { worker_role } => write!(
                formatter,
                "'{worker_role}' is not a canonical §6.5 worker role"
            ),
            Self::RoleNotCanonicalForGate {
                gate,
                worker_role,
                expected,
            } => write!(
                formatter,
                "{worker_role} does not carry the {} gate; the table names {expected}",
                gate.table_name()
            ),
            Self::ProjectRevisionRequired => {
                write!(formatter, "the reconciliation names no project revision")
            }
        }
    }
}

/// A specialist handoff or reconciliation failure.
#[derive(Debug)]
pub enum SpecialistGateError {
    /// The ledger refused the write.
    Ledger(LedgerError),
    /// The gate refused the handoff.
    Rejected(SpecialistGateDefect),
}

impl From<LedgerError> for SpecialistGateError {
    fn from(error: LedgerError) -> Self {
        Self::Ledger(error)
    }
}

impl From<rusqlite::Error> for SpecialistGateError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Ledger(LedgerError::Sqlite(error))
    }
}

impl fmt::Display for SpecialistGateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ledger(error) => write!(formatter, "{error}"),
            Self::Rejected(defect) => write!(formatter, "{defect}"),
        }
    }
}

impl std::error::Error for SpecialistGateError {}

/// The orchestrator's reconciliation request (TA §76.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecialistReconciliationRequest {
    /// Owning project.
    pub project_id: String,
    /// The one shared contract the handoffs are reconciled against.
    pub contract_id: String,
    /// The current project revision.
    pub current_project_revision: u64,
    /// The gates the contract requires at this revision.
    pub required_gates: Vec<SpecialistGate>,
}

/// The orchestrator's reconciliation of specialist handoffs against one
/// shared contract and the current project revision.
///
/// The reconciliation is a projection and a recommendation. It holds no
/// completion, promotion, approval, or external-effect decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecialistReconciliation {
    /// Owning project.
    pub project_id: String,
    /// The one shared contract the handoffs were reconciled against.
    pub contract_id: String,
    /// The project revision the reconciliation was taken at.
    pub project_revision: u64,
    /// Handoffs grounded on the current project revision.
    pub reconciled: Vec<SpecialistHandoff>,
    /// Handoffs grounded on any other revision: stale, and never re-anchored
    /// silently.
    pub stale: Vec<SpecialistHandoff>,
    /// Gates whose latest current-revision handoff carries unresolved issues.
    pub blocking_gates: Vec<SpecialistGate>,
    /// Required gates with no current-revision handoff.
    pub missing_gates: Vec<SpecialistGate>,
    /// The ledger sequence of the `specialist.gates_reconciled` event.
    pub event_sequence: u64,
    /// Reconciliation time, epoch seconds.
    pub reconciled_at: u64,
}

impl SpecialistReconciliation {
    /// Whether the reconciliation holds progress on the contract.
    ///
    /// Holding progress is all a reconciliation can do: the authority that
    /// resolves a blocking gate or fills a missing one is the authority named
    /// by that gate's required evidence.
    pub fn holds_progress(&self) -> bool {
        !self.blocking_gates.is_empty() || !self.missing_gates.is_empty()
    }
}

fn require_non_empty(value: &str, field: &'static str) -> Result<(), SpecialistGateDefect> {
    if value.trim().is_empty() {
        return Err(SpecialistGateDefect::MissingField { field });
    }
    Ok(())
}

fn require_non_empty_list(
    values: &[String],
    field: &'static str,
) -> Result<(), SpecialistGateDefect> {
    if values.is_empty() || values.iter().any(|value| value.trim().is_empty()) {
        return Err(SpecialistGateDefect::MissingField { field });
    }
    Ok(())
}

/// Validate a specialist handoff against technical architecture §76.3.
pub fn validate_specialist_handoff(
    handoff: &SpecialistHandoff,
) -> Result<(), SpecialistGateDefect> {
    require_non_empty(&handoff.handoff_id, "handoffId")?;
    require_non_empty(&handoff.project_id, "projectId")?;
    require_non_empty(&handoff.task_id, "taskId")?;
    require_non_empty(&handoff.contract_id, "contractId")?;
    require_non_empty(&handoff.worker_role, "workerRole")?;
    require_non_empty(&handoff.recommended_next_action, "recommendedNextAction")?;
    require_non_empty_list(&handoff.evidence_references, "evidenceReferences")?;
    if handoff
        .unresolved_issues
        .iter()
        .any(|issue| issue.trim().is_empty())
    {
        return Err(SpecialistGateDefect::MissingField {
            field: "unresolvedIssues",
        });
    }
    let Some(role) = handoff.role() else {
        return Err(SpecialistGateDefect::UnknownWorkerRole {
            worker_role: handoff.worker_role.clone(),
        });
    };
    if !handoff.gate.authorizes_role(role) {
        return Err(SpecialistGateDefect::RoleNotCanonicalForGate {
            gate: handoff.gate,
            worker_role: handoff.worker_role.clone(),
            expected: handoff
                .gate
                .canonical_roles()
                .iter()
                .map(|role| role.as_str())
                .collect::<Vec<_>>()
                .join(" or "),
        });
    }
    Ok(())
}

fn decode_handoff(body: &str) -> Result<SpecialistHandoffRecord, SpecialistGateError> {
    serde_json::from_str(body)
        .map_err(json_decode_error)
        .map_err(SpecialistGateError::Ledger)
}

impl Ledger {
    /// Validate and durably record a specialist gate handoff.
    ///
    /// Recording is idempotent under `handoff_id`: repeating the same handoff
    /// returns the stored record, and a different handoff under the same
    /// identity is an [`LedgerError::IdempotencyConflict`]. The durable
    /// `specialist.handoff_recorded` event is appended in the same
    /// transaction, so the handoff replays from the event stream.
    pub fn record_specialist_handoff(
        &self,
        handoff: &SpecialistHandoff,
        now: u64,
    ) -> Result<SpecialistHandoffRecord, SpecialistGateError> {
        validate_specialist_handoff(handoff).map_err(SpecialistGateError::Rejected)?;
        let mut connection = self.lock_connection();
        let transaction = connection.transaction()?;
        let existing: Option<String> = transaction
            .query_row(
                "SELECT body FROM specialist_handoffs WHERE handoff_id = ?1",
                params![handoff.handoff_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(existing) = existing {
            let record = decode_handoff(&existing)?;
            if record.handoff == *handoff {
                return Ok(record);
            }
            return Err(SpecialistGateError::Ledger(
                LedgerError::IdempotencyConflict(handoff.handoff_id.clone()),
            ));
        }
        let event_sequence = next_sequence(&transaction, &handoff.project_id)?;
        let record = SpecialistHandoffRecord {
            handoff: handoff.clone(),
            event_sequence,
            recorded_at: now,
        };
        let body = serde_json::to_string(&record).map_err(json_encode_error)?;
        transaction.execute(
            "INSERT INTO specialist_handoffs
                (handoff_id, project_id, task_id, gate, worker_role, contract_id,
                 project_revision, recorded_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                handoff.handoff_id,
                handoff.project_id,
                handoff.task_id,
                handoff.gate.as_str(),
                handoff.worker_role,
                handoff.contract_id,
                handoff.project_revision as i64,
                now as i64,
                body,
            ],
        )?;
        append_event(
            &transaction,
            &handoff.project_id,
            event_sequence,
            "specialist.handoff_recorded",
            Some(handoff.task_id.as_str()),
            &serde_json::json!({
                "handoffId": handoff.handoff_id,
                "gate": handoff.gate.as_str(),
                "workerRole": handoff.worker_role,
                "contractId": handoff.contract_id,
                "projectRevision": handoff.project_revision,
                "evidenceReferences": handoff.evidence_references,
                "blocking": handoff.is_blocking(),
                "requiredEvidence": handoff.gate.required_evidence(),
            }),
            now,
        )?;
        transaction.commit()?;
        Ok(record)
    }

    /// The specialist handoff with `handoff_id`, when it exists.
    pub fn specialist_handoff(
        &self,
        handoff_id: &str,
    ) -> Result<Option<SpecialistHandoffRecord>, SpecialistGateError> {
        let connection = self.lock_connection();
        let body: Option<String> = connection
            .query_row(
                "SELECT body FROM specialist_handoffs WHERE handoff_id = ?1",
                params![handoff_id],
                |row| row.get(0),
            )
            .optional()?;
        match body {
            Some(body) => Ok(Some(decode_handoff(&body)?)),
            None => Ok(None),
        }
    }

    /// Every handoff recorded for one shared contract, in recording order.
    pub fn specialist_handoffs(
        &self,
        project_id: &str,
        contract_id: &str,
    ) -> Result<Vec<SpecialistHandoffRecord>, SpecialistGateError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(
            "SELECT body FROM specialist_handoffs
             WHERE project_id = ?1 AND contract_id = ?2
             ORDER BY recorded_at ASC, handoff_id ASC",
        )?;
        let bodies = statement
            .query_map(params![project_id, contract_id], |row| {
                row.get::<_, String>(0)
            })?
            .collect::<Result<Vec<String>, rusqlite::Error>>()?;
        let mut records = Vec::with_capacity(bodies.len());
        for body in bodies {
            records.push(decode_handoff(&body)?);
        }
        Ok(records)
    }

    /// Reconcile the specialist handoffs of one shared contract against the
    /// current project revision, as the orchestrator does (TA §76.3).
    ///
    /// Handoffs grounded on any revision other than the current one are
    /// stale: they are reported and never re-anchored silently. The
    /// reconciliation records the durable `specialist.gates_reconciled` event
    /// and holds no completion, promotion, approval, or external-effect
    /// decision.
    pub fn reconcile_specialist_handoffs(
        &self,
        request: &SpecialistReconciliationRequest,
        now: u64,
    ) -> Result<SpecialistReconciliation, SpecialistGateError> {
        require_non_empty(&request.project_id, "projectId")
            .map_err(SpecialistGateError::Rejected)?;
        require_non_empty(&request.contract_id, "contractId")
            .map_err(SpecialistGateError::Rejected)?;
        if request.current_project_revision == 0 {
            return Err(SpecialistGateError::Rejected(
                SpecialistGateDefect::ProjectRevisionRequired,
            ));
        }
        let mut records = self.specialist_handoffs(&request.project_id, &request.contract_id)?;
        records.sort_by(|left, right| {
            (left.recorded_at, &left.handoff.handoff_id)
                .cmp(&(right.recorded_at, &right.handoff.handoff_id))
        });
        let mut reconciled = Vec::new();
        let mut stale = Vec::new();
        let mut latest: BTreeMap<SpecialistGate, SpecialistHandoff> = BTreeMap::new();
        for record in records {
            let handoff = record.handoff;
            if handoff.project_revision == request.current_project_revision {
                latest.insert(handoff.gate, handoff.clone());
                reconciled.push(handoff);
            } else {
                stale.push(handoff);
            }
        }
        let blocking_gates: Vec<SpecialistGate> = SpecialistGate::ALL
            .into_iter()
            .filter(|gate| {
                latest
                    .get(gate)
                    .is_some_and(|handoff| handoff.is_blocking())
            })
            .collect();
        let missing_gates: Vec<SpecialistGate> = SpecialistGate::ALL
            .into_iter()
            .filter(|gate| request.required_gates.contains(gate) && !latest.contains_key(gate))
            .collect();
        let mut connection = self.lock_connection();
        let transaction = connection.transaction()?;
        let event_sequence = next_sequence(&transaction, &request.project_id)?;
        append_event(
            &transaction,
            &request.project_id,
            event_sequence,
            "specialist.gates_reconciled",
            None,
            &serde_json::json!({
                "contractId": request.contract_id,
                "projectRevision": request.current_project_revision,
                "reconciledHandoffIds": reconciled
                    .iter()
                    .map(|handoff| handoff.handoff_id.as_str())
                    .collect::<Vec<_>>(),
                "staleHandoffIds": stale
                    .iter()
                    .map(|handoff| handoff.handoff_id.as_str())
                    .collect::<Vec<_>>(),
                "blockingGates": blocking_gates
                    .iter()
                    .map(|gate| gate.as_str())
                    .collect::<Vec<_>>(),
                "missingGates": missing_gates
                    .iter()
                    .map(|gate| gate.as_str())
                    .collect::<Vec<_>>(),
                "requiredGates": request
                    .required_gates
                    .iter()
                    .map(|gate| gate.as_str())
                    .collect::<Vec<_>>(),
            }),
            now,
        )?;
        transaction.commit()?;
        Ok(SpecialistReconciliation {
            project_id: request.project_id.clone(),
            contract_id: request.contract_id.clone(),
            project_revision: request.current_project_revision,
            reconciled,
            stale,
            blocking_gates,
            missing_gates,
            event_sequence,
            reconciled_at: now,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ledger() -> Ledger {
        Ledger::open_in_memory().expect("in-memory ledger")
    }

    fn handoff(gate: SpecialistGate, role: &str, handoff_id: &str) -> SpecialistHandoff {
        SpecialistHandoff {
            handoff_id: handoff_id.to_owned(),
            project_id: "p1".to_owned(),
            task_id: "t1".to_owned(),
            gate,
            worker_role: role.to_owned(),
            contract_id: "contract-1".to_owned(),
            project_revision: 12,
            evidence_references: vec!["ev-1".to_owned()],
            recommended_next_action: "continue with the current contract".to_owned(),
            unresolved_issues: Vec::new(),
        }
    }

    fn reconciliation(required: &[SpecialistGate]) -> SpecialistReconciliationRequest {
        SpecialistReconciliationRequest {
            project_id: "p1".to_owned(),
            contract_id: "contract-1".to_owned(),
            current_project_revision: 12,
            required_gates: required.to_vec(),
        }
    }

    #[test]
    fn the_gate_vocabulary_is_the_ten_section_76_3_gates() {
        let mut tokens: Vec<&str> = SpecialistGate::ALL
            .into_iter()
            .map(SpecialistGate::as_str)
            .collect();
        tokens.sort_unstable();
        assert_eq!(
            tokens,
            vec![
                "adversarial_critique",
                "diagnostics",
                "diff_aware_patching",
                "integration_doubles",
                "memory_index_update",
                "orchestration",
                "release_preparation",
                "schema_type_consistency",
                "security_scanning",
                "validation",
            ]
        );
        for gate in SpecialistGate::ALL {
            assert_eq!(SpecialistGate::parse(gate.as_str()), Some(gate));
        }
        assert_eq!(SpecialistGate::parse("security"), None);
    }

    #[test]
    fn every_gate_dispatches_only_to_its_canonical_section_6_5_roles() {
        let expected: [(SpecialistGate, &[WorkerRole]); 10] = [
            (
                SpecialistGate::Orchestration,
                &[WorkerRole::PrimaryOrchestrator],
            ),
            (
                SpecialistGate::SecurityScanning,
                &[WorkerRole::SecurityWorker],
            ),
            (
                SpecialistGate::SchemaTypeConsistency,
                &[WorkerRole::ReconciliationWorker],
            ),
            (
                SpecialistGate::DiffAwarePatching,
                &[
                    WorkerRole::DebuggingWorker,
                    WorkerRole::UiWorker,
                    WorkerRole::AndroidDataAndIntegrationWorker,
                ],
            ),
            (
                SpecialistGate::Diagnostics,
                &[WorkerRole::DiagnosticWorker, WorkerRole::DebuggingWorker],
            ),
            (
                SpecialistGate::Validation,
                &[
                    WorkerRole::TestAndQaWorker,
                    WorkerRole::EmulatorDriverWorker,
                    WorkerRole::VisualQaWorker,
                ],
            ),
            (
                SpecialistGate::MemoryIndexUpdate,
                &[WorkerRole::DocumentationWorker],
            ),
            (
                SpecialistGate::ReleasePreparation,
                &[WorkerRole::ReleaseWorker],
            ),
            (
                SpecialistGate::AdversarialCritique,
                &[WorkerRole::CriticWorker],
            ),
            (
                SpecialistGate::IntegrationDoubles,
                &[WorkerRole::IntegrationDoubleWorker],
            ),
        ];
        for (gate, roles) in expected {
            assert_eq!(gate.canonical_roles(), roles, "{gate:?}");
            for role in roles {
                assert!(WorkerRole::ALL.contains(role), "{role:?} is not registered");
                assert!(gate.authorizes_role(*role));
            }
            assert!(!gate.required_evidence().trim().is_empty());
            assert!(!gate.table_name().trim().is_empty());
        }
        // No gate ever authorizes a role outside its own row.
        assert!(!SpecialistGate::SecurityScanning.authorizes_role(WorkerRole::UiWorker));
        assert!(!SpecialistGate::Validation.authorizes_role(WorkerRole::PrimaryOrchestrator));
        assert!(!SpecialistGate::MemoryIndexUpdate.authorizes_role(WorkerRole::ReleaseWorker));
    }

    #[test]
    fn a_handoff_is_durable_replayable_and_idempotent() {
        let ledger = ledger();
        let handoff = handoff(
            SpecialistGate::SecurityScanning,
            "Security Worker",
            "handoff-1",
        );
        let first = ledger
            .record_specialist_handoff(&handoff, 100)
            .expect("record");
        let replay = ledger
            .record_specialist_handoff(&handoff, 200)
            .expect("idempotent");
        assert_eq!(first, replay);
        assert_eq!(
            ledger
                .specialist_handoff("handoff-1")
                .expect("read")
                .expect("present"),
            first
        );
        assert_eq!(ledger.specialist_handoff("handoff-9").expect("read"), None);
        let events = ledger.events_after("p1", 0).expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "specialist.handoff_recorded");
        assert_eq!(events[0].sequence, first.event_sequence);
        assert_eq!(events[0].task_id.as_deref(), Some("t1"));
        let payload = &events[0].payload;
        assert_eq!(payload["handoffId"], "handoff-1");
        assert_eq!(payload["gate"], "security_scanning");
        assert_eq!(payload["workerRole"], "Security Worker");
        assert_eq!(payload["contractId"], "contract-1");
        assert_eq!(payload["projectRevision"], 12);
        assert_eq!(payload["blocking"], false);
        assert_eq!(
            payload["requiredEvidence"],
            "Security and dependency evidence before commit or artifact promotion"
        );
        let mut other = handoff.clone();
        other.recommended_next_action = "something else".to_owned();
        let conflict = ledger.record_specialist_handoff(&other, 300);
        assert!(matches!(
            conflict,
            Err(SpecialistGateError::Ledger(
                LedgerError::IdempotencyConflict(_)
            ))
        ));
    }

    #[test]
    fn a_handoff_only_dispatches_to_the_role_its_gate_names() {
        let ledger = ledger();
        let unknown = handoff(SpecialistGate::SecurityScanning, "Security Llama", "h-1");
        assert_eq!(
            ledger
                .record_specialist_handoff(&unknown, 100)
                .unwrap_err()
                .to_string(),
            "UNKNOWN_WORKER_ROLE: 'Security Llama' is not a canonical §6.5 worker role"
        );
        let wrong = handoff(SpecialistGate::SecurityScanning, "UI Worker", "h-2");
        assert_eq!(
            ledger
                .record_specialist_handoff(&wrong, 100)
                .unwrap_err()
                .to_string(),
            "ROLE_NOT_CANONICAL_FOR_GATE: UI Worker does not carry the Security scanning gate; the table names Security Worker"
        );
        // The role names are matched exactly against the registry spelling.
        let case = handoff(SpecialistGate::SecurityScanning, "security worker", "h-3");
        assert!(matches!(
            ledger.record_specialist_handoff(&case, 100),
            Err(SpecialistGateError::Rejected(
                SpecialistGateDefect::UnknownWorkerRole { .. }
            ))
        ));
        assert!(ledger.events_after("p1", 0).expect("events").is_empty());
        // A gate that names two roles accepts either of them.
        for (index, role) in ["Diagnostic Worker", "Debugging Worker"]
            .into_iter()
            .enumerate()
        {
            let id = format!("h-diag-{index}");
            ledger
                .record_specialist_handoff(&handoff(SpecialistGate::Diagnostics, role, &id), 100)
                .expect("canonical role carries the gate");
        }
    }

    #[test]
    fn a_worker_report_without_evidence_references_is_no_evidence() {
        let ledger = ledger();
        let mut report = handoff(SpecialistGate::Validation, "Test and QA Worker", "h-1");
        report.evidence_references.clear();
        assert_eq!(
            ledger
                .record_specialist_handoff(&report, 100)
                .unwrap_err()
                .to_string(),
            "MISSING_HANDOFF_FIELD: evidenceReferences is required"
        );
        report.evidence_references = vec!["  ".to_owned()];
        assert!(matches!(
            ledger.record_specialist_handoff(&report, 100),
            Err(SpecialistGateError::Rejected(
                SpecialistGateDefect::MissingField {
                    field: "evidenceReferences"
                }
            ))
        ));
        report.evidence_references = vec!["ev-1".to_owned()];
        report.contract_id = " ".to_owned();
        assert!(matches!(
            ledger.record_specialist_handoff(&report, 100),
            Err(SpecialistGateError::Rejected(
                SpecialistGateDefect::MissingField {
                    field: "contractId"
                }
            ))
        ));
        report.contract_id = "contract-1".to_owned();
        report.project_revision = 0;
        // A revision is the caller's binding input; the ledger records what
        // it is told and reconciliation refuses any non-current revision.
        assert!(ledger.record_specialist_handoff(&report, 100).is_ok());
        let refused = ledger
            .reconcile_specialist_handoffs(
                &SpecialistReconciliationRequest {
                    current_project_revision: 0,
                    ..reconciliation(&[SpecialistGate::Validation])
                },
                200,
            )
            .expect_err("no revision");
        assert_eq!(
            refused.to_string(),
            "PROJECT_REVISION_REQUIRED: the reconciliation names no project revision"
        );
    }

    #[test]
    fn the_orchestrator_reconciles_handoffs_at_the_current_revision() {
        let ledger = ledger();
        let current = handoff(SpecialistGate::SecurityScanning, "Security Worker", "h-sec");
        let mut earlier = handoff(
            SpecialistGate::Validation,
            "Test and QA Worker",
            "h-val-old",
        );
        earlier.project_revision = 11;
        ledger
            .record_specialist_handoff(&earlier, 100)
            .expect("record");
        ledger
            .record_specialist_handoff(&current, 101)
            .expect("record");
        let mut other_contract = handoff(
            SpecialistGate::ReleasePreparation,
            "Release Worker",
            "h-rel",
        );
        other_contract.contract_id = "contract-2".to_owned();
        ledger
            .record_specialist_handoff(&other_contract, 102)
            .expect("record");

        let reconciled = ledger
            .reconcile_specialist_handoffs(
                &reconciliation(&[
                    SpecialistGate::SecurityScanning,
                    SpecialistGate::Validation,
                    SpecialistGate::AdversarialCritique,
                ]),
                200,
            )
            .expect("reconcile");
        assert_eq!(reconciled.project_id, "p1");
        assert_eq!(reconciled.contract_id, "contract-1");
        assert_eq!(reconciled.project_revision, 12);
        assert_eq!(
            reconciled
                .reconciled
                .iter()
                .map(|handoff| handoff.handoff_id.as_str())
                .collect::<Vec<_>>(),
            vec!["h-sec"]
        );
        assert_eq!(
            reconciled
                .stale
                .iter()
                .map(|handoff| handoff.handoff_id.as_str())
                .collect::<Vec<_>>(),
            vec!["h-val-old"]
        );
        assert_eq!(
            reconciled.missing_gates,
            vec![
                SpecialistGate::Validation,
                SpecialistGate::AdversarialCritique
            ]
        );
        assert!(reconciled.blocking_gates.is_empty());
        assert!(reconciled.holds_progress());

        let events = ledger.events_after("p1", 0).expect("events");
        let event = events
            .iter()
            .find(|event| event.event_type == "specialist.gates_reconciled")
            .expect("reconciliation event");
        assert_eq!(event.sequence, reconciled.event_sequence);
        assert_eq!(event.payload["contractId"], "contract-1");
        assert_eq!(event.payload["projectRevision"], 12);
        assert_eq!(
            event.payload["reconciledHandoffIds"],
            serde_json::json!(["h-sec"])
        );
        assert_eq!(
            event.payload["staleHandoffIds"],
            serde_json::json!(["h-val-old"])
        );
        assert_eq!(
            event.payload["missingGates"],
            serde_json::json!(["validation", "adversarial_critique"])
        );
        assert_eq!(event.payload["blockingGates"], serde_json::json!([]));
    }

    #[test]
    fn a_blocking_finding_holds_the_scope_until_a_current_handoff_clears_it() {
        let ledger = ledger();
        let mut blocked = handoff(
            SpecialistGate::SecurityScanning,
            "Security Worker",
            "h-sec-1",
        );
        blocked.unresolved_issues = vec!["hard-coded API key in BuildConfig".to_owned()];
        ledger
            .record_specialist_handoff(&blocked, 100)
            .expect("record");
        let request = reconciliation(&[SpecialistGate::SecurityScanning]);
        let held = ledger
            .reconcile_specialist_handoffs(&request, 200)
            .expect("reconcile");
        assert_eq!(held.blocking_gates, vec![SpecialistGate::SecurityScanning]);
        assert!(held.holds_progress());
        assert!(held.reconciled[0].is_blocking());

        // A later handoff at the same current revision that resolves the
        // finding clears the gate; the earlier handoff stays durably recorded.
        let cleared = handoff(
            SpecialistGate::SecurityScanning,
            "Security Worker",
            "h-sec-2",
        );
        ledger
            .record_specialist_handoff(&cleared, 300)
            .expect("record");
        let open = ledger
            .reconcile_specialist_handoffs(&request, 400)
            .expect("reconcile");
        assert!(open.blocking_gates.is_empty());
        assert!(open.missing_gates.is_empty());
        assert!(!open.holds_progress());
        assert_eq!(open.reconciled.len(), 2);
        assert_eq!(
            ledger
                .specialist_handoffs("p1", "contract-1")
                .expect("handoffs")
                .len(),
            2
        );
    }

    #[test]
    fn reconciliation_moves_no_task_state_and_grants_no_authority() {
        let ledger = ledger();
        let task = ledger.create_task("p1", "t1", "admitted").expect("task");
        let before = task.clone();
        let mut held = handoff(
            SpecialistGate::ReleasePreparation,
            "Release Worker",
            "h-rel",
        );
        held.unresolved_issues = vec!["signing certificate missing".to_owned()];
        ledger
            .record_specialist_handoff(&held, 100)
            .expect("record");
        let reconciled = ledger
            .reconcile_specialist_handoffs(
                &reconciliation(&[SpecialistGate::ReleasePreparation]),
                200,
            )
            .expect("reconcile");
        assert_eq!(
            reconciled.blocking_gates,
            vec![SpecialistGate::ReleasePreparation]
        );
        let after = ledger.task("t1").expect("task").expect("present");
        assert_eq!(after, before);
        assert!(!after.reason.contains("complete"));
        // The only event types the reconciliation wrote are the handoff
        // record and the reconciliation itself.
        let kinds: Vec<String> = ledger
            .events_after("p1", 0)
            .expect("events")
            .into_iter()
            .map(|event| event.event_type)
            .filter(|kind| kind.starts_with("specialist.") || kind.starts_with("continuation."))
            .collect();
        assert_eq!(
            kinds,
            vec![
                "specialist.handoff_recorded".to_owned(),
                "specialist.gates_reconciled".to_owned()
            ]
        );
    }

    #[test]
    fn the_same_gate_and_revision_replay_from_the_durable_rows() {
        let ledger = ledger();
        let gate = SpecialistGate::SchemaTypeConsistency;
        let recorded = handoff(gate, "Reconciliation Worker", "h-schema");
        ledger
            .record_specialist_handoff(&recorded, 100)
            .expect("record");
        let first = ledger
            .reconcile_specialist_handoffs(&reconciliation(&[gate]), 200)
            .expect("reconcile");
        let second = ledger
            .reconcile_specialist_handoffs(&reconciliation(&[gate]), 300)
            .expect("reconcile");
        assert_eq!(first.reconciled, second.reconciled);
        assert_eq!(first.stale, second.stale);
        assert_eq!(first.blocking_gates, second.blocking_gates);
        assert_eq!(first.missing_gates, second.missing_gates);
        assert!(second.event_sequence > first.event_sequence);
        // The stored body round-trips through the gate token.
        let gate_token = gate.as_str();
        assert_eq!(SpecialistGate::parse(gate_token), Some(gate));
        assert_eq!(
            ledger
                .specialist_handoffs("p1", "contract-1")
                .expect("handoffs")[0]
                .handoff
                .gate
                .as_str(),
            gate_token
        );
    }
}
