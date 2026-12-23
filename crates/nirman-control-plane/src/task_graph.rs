//! The durable task graph (TA §23.1; BS §80.5.4; milestone M18).
//!
//! Each autonomous task is a durable directed graph, not a flat progress
//! string. [`TaskNode`] is the canonical `TaskNode` of SCHEMAS §1.60 and
//! [`TaskPhase`] the canonical `TaskPhase` of SCHEMAS §1.59; the store persists
//! nodes and their dependency edges in the SQLite ledger, so the graph survives
//! a control-plane restart and children replay in order.
//!
//! The graph carries no authority. A node is `completed` only after its
//! evidence requirements pass: [`TaskGraphStore::complete_node`] refuses a
//! completion with no evidence-bearing output, and a model summary can never
//! stand in for one (TA §23.1).

use crate::ledger::{
    Ledger, LedgerError, append_event, json_decode_error, json_encode_error, next_sequence,
    now_epoch,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `TaskNode.kind` (SCHEMAS §1.60).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskNodeKind {
    /// The root goal.
    Goal,
    /// An extracted requirement.
    Requirement,
    /// A worker task.
    WorkerTask,
    /// A validation step.
    Validation,
    /// A checkpoint.
    Checkpoint,
    /// An approval request.
    Approval,
    /// A recovery attempt.
    RecoveryAttempt,
    /// Final evidence.
    Evidence,
}

impl TaskNodeKind {
    /// Every member of the closed set.
    pub const ALL: [Self; 8] = [
        Self::Goal,
        Self::Requirement,
        Self::WorkerTask,
        Self::Validation,
        Self::Checkpoint,
        Self::Approval,
        Self::RecoveryAttempt,
        Self::Evidence,
    ];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Goal => "goal",
            Self::Requirement => "requirement",
            Self::WorkerTask => "worker_task",
            Self::Validation => "validation",
            Self::Checkpoint => "checkpoint",
            Self::Approval => "approval",
            Self::RecoveryAttempt => "recovery_attempt",
            Self::Evidence => "evidence",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == token)
    }
}

/// `TaskNode.status` (SCHEMAS §1.60).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskNodeStatus {
    /// Not yet admitted.
    Pending,
    /// Dependencies satisfied.
    Ready,
    /// Executing.
    Running,
    /// Waiting for an approval.
    WaitingApproval,
    /// Waiting for a resource.
    WaitingResource,
    /// Finished with passing evidence.
    Completed,
    /// Finished without passing evidence.
    Failed,
    /// Cannot proceed.
    Blocked,
    /// Deliberately not run.
    Skipped,
    /// Cancelled.
    Cancelled,
}

impl TaskNodeStatus {
    /// Every member of the closed set.
    pub const ALL: [Self; 10] = [
        Self::Pending,
        Self::Ready,
        Self::Running,
        Self::WaitingApproval,
        Self::WaitingResource,
        Self::Completed,
        Self::Failed,
        Self::Blocked,
        Self::Skipped,
        Self::Cancelled,
    ];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Ready => "ready",
            Self::Running => "running",
            Self::WaitingApproval => "waiting_approval",
            Self::WaitingResource => "waiting_resource",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Blocked => "blocked",
            Self::Skipped => "skipped",
            Self::Cancelled => "cancelled",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|status| status.as_str() == token)
    }

    /// Whether the node reached a state it never leaves.
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Skipped | Self::Cancelled
        )
    }

    /// Whether the node counts as satisfied for a dependent.
    pub fn satisfies_dependency(self) -> bool {
        self == Self::Completed
    }
}

/// `TaskNode.joinPolicy` (SCHEMAS §1.60).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JoinPolicy {
    /// Every dependency must satisfy.
    All,
    /// One dependency must satisfy.
    Any,
    /// A quorum of dependencies must satisfy.
    Quorum,
    /// Dependencies are advisory.
    Optional,
}

impl JoinPolicy {
    /// Every member of the closed set.
    pub const ALL: [Self; 4] = [Self::All, Self::Any, Self::Quorum, Self::Optional];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::Any => "ANY",
            Self::Quorum => "QUORUM",
            Self::Optional => "OPTIONAL",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|policy| policy.as_str() == token)
    }
}

/// `TaskNode.dependencyFailurePolicy` (SCHEMAS §1.60).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DependencyFailurePolicy {
    /// A failed dependency fails the dependent.
    Propagate,
    /// A failed dependency is recorded but does not fail the dependent.
    Isolate,
    /// A failed dependency escalates the dependent.
    Escalate,
}

impl DependencyFailurePolicy {
    /// Every member of the closed set.
    pub const ALL: [Self; 3] = [Self::Propagate, Self::Isolate, Self::Escalate];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Propagate => "PROPAGATE",
            Self::Isolate => "ISOLATE",
            Self::Escalate => "ESCALATE",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|policy| policy.as_str() == token)
    }
}

/// `TaskNode.staleOutcomePolicy` (SCHEMAS §1.60).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StaleOutcomePolicy {
    /// A stale worker outcome is rejected.
    Reject,
    /// A stale worker outcome is revalidated before use.
    Revalidate,
}

impl StaleOutcomePolicy {
    /// Every member of the closed set.
    pub const ALL: [Self; 2] = [Self::Reject, Self::Revalidate];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reject => "REJECT",
            Self::Revalidate => "REVALIDATE",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|policy| policy.as_str() == token)
    }
}

/// `TaskNode` (SCHEMAS §1.60), field for field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskNode {
    /// Node identity.
    pub task_id: String,
    /// Containing phase.
    pub phase_id: String,
    /// What the node represents.
    pub kind: TaskNodeKind,
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Worker role.
    pub role: String,
    /// Status.
    pub status: TaskNodeStatus,
    /// Prerequisite node ids.
    pub dependencies: Vec<String>,
    /// Input references.
    pub input_refs: Vec<String>,
    /// Output (evidence) references.
    pub output_refs: Vec<String>,
    /// Validation plan reference.
    pub validation_plan: Option<String>,
    /// Attempts already made.
    pub attempt_count: u32,
    /// Attempt ceiling.
    pub max_attempts: u32,
    /// Fingerprint of the last failure.
    pub failure_fingerprint: Option<String>,
    /// Assigned worker.
    pub assigned_worker: Option<String>,
    /// Start time, epoch seconds.
    pub started_at: Option<u64>,
    /// Completion time, epoch seconds.
    pub completed_at: Option<u64>,
    /// Join policy over [`Self::dependencies`].
    pub join_policy: JoinPolicy,
    /// The threshold a `QUORUM` join requires.
    ///
    /// It is bound to this node's own dependency list, so a quorum of
    /// `1..=dependencies.len()` completed dependencies is always satisfiable and
    /// anything else is a configuration error the store refuses. It is
    /// meaningless for `ALL`, `ANY`, and `OPTIONAL` and is ignored there.
    pub quorum_count: Option<u32>,
    /// How a failed dependency affects this node.
    pub dependency_failure_policy: DependencyFailurePolicy,
    /// Transport redelivery attempts (1–8, default 3).
    pub delivery_attempt_policy: u8,
    /// Plan revision this node belongs to.
    pub plan_revision: String,
    /// Execution epoch this node belongs to.
    pub execution_epoch_id: String,
    /// How a stale worker outcome is treated.
    pub stale_outcome_policy: StaleOutcomePolicy,
}

impl TaskNode {
    /// Build a node with every unspecified field at its documented default.
    ///
    /// `max_attempts` is a caller parameter because SCHEMAS §1.60 specifies no
    /// default for it. `delivery_attempt_policy` is 3, the schema's fixed
    /// default; `join_policy` is `ALL`, `dependency_failure_policy` is
    /// `PROPAGATE`, and `stale_outcome_policy` is `REJECT`, the conservative
    /// choice for each closed set.
    pub fn new(
        task_id: impl Into<String>,
        phase_id: impl Into<String>,
        kind: TaskNodeKind,
        name: impl Into<String>,
        max_attempts: u32,
    ) -> Self {
        let name = name.into();
        Self {
            task_id: task_id.into(),
            phase_id: phase_id.into(),
            kind,
            description: String::new(),
            name,
            role: String::new(),
            status: TaskNodeStatus::Pending,
            dependencies: Vec::new(),
            input_refs: Vec::new(),
            output_refs: Vec::new(),
            validation_plan: None,
            attempt_count: 0,
            max_attempts,
            failure_fingerprint: None,
            assigned_worker: None,
            started_at: None,
            completed_at: None,
            join_policy: JoinPolicy::All,
            quorum_count: None,
            dependency_failure_policy: DependencyFailurePolicy::Propagate,
            delivery_attempt_policy: 3,
            plan_revision: String::new(),
            execution_epoch_id: String::new(),
            stale_outcome_policy: StaleOutcomePolicy::Reject,
        }
    }

    /// Verify that a `QUORUM` join declares a threshold its dependencies can
    /// reach, and that a non-quorum join declares none.
    ///
    /// A `QUORUM` node without a threshold would silently never be ready, and
    /// a threshold above the number of dependencies would block the node
    /// forever; both are refused rather than accepted as unreadable
    /// configuration. A threshold on a non-quorum join is refused too, because
    /// it would be dead configuration a reader could mistake for a constraint
    /// (TA §23.1).
    pub fn validate_join_policy(&self) -> Result<(), LedgerError> {
        match (self.join_policy, self.quorum_count) {
            (JoinPolicy::Quorum, Some(quorum)) => {
                let dependencies = self.dependencies.len() as u32;
                if quorum == 0 || quorum > dependencies {
                    return Err(LedgerError::InvalidQuorumCount {
                        task_id: self.task_id.clone(),
                        join_policy: self.join_policy.as_str().to_owned(),
                        quorum_count: quorum,
                        dependencies,
                    });
                }
                Ok(())
            }
            (JoinPolicy::Quorum, None) => Err(LedgerError::InvalidQuorumCount {
                task_id: self.task_id.clone(),
                join_policy: self.join_policy.as_str().to_owned(),
                quorum_count: 0,
                dependencies: self.dependencies.len() as u32,
            }),
            (_, Some(quorum)) => Err(LedgerError::InvalidQuorumCount {
                task_id: self.task_id.clone(),
                join_policy: self.join_policy.as_str().to_owned(),
                quorum_count: quorum,
                dependencies: self.dependencies.len() as u32,
            }),
            (_, None) => Ok(()),
        }
    }
}

/// `TaskPhase` (SCHEMAS §1.59), field for field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskPhase {
    /// Phase identity.
    pub phase_id: String,
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Position in the graph.
    pub order: u32,
    /// Phase status.
    pub status: String,
    /// The phase's nodes.
    pub tasks: Vec<TaskNode>,
    /// Criteria to enter the phase.
    pub entry_criteria: Vec<String>,
    /// Criteria to leave the phase.
    pub exit_criteria: Vec<String>,
}

/// The durable task-graph store over the SQLite ledger.
pub struct TaskGraphStore<'a> {
    ledger: &'a Ledger,
}

impl<'a> TaskGraphStore<'a> {
    /// Create a store over `ledger`.
    pub fn new(ledger: &'a Ledger) -> Self {
        Self { ledger }
    }

    /// Insert or replace one node and its outgoing dependency edges.
    ///
    /// The edge direction is prerequisite → dependent: `from_task_id` is the
    /// dependency and `to_task_id` is the node that lists it.
    pub fn upsert_node(&self, project_id: &str, node: &TaskNode) -> Result<TaskNode, LedgerError> {
        if node.task_id.is_empty() {
            return Err(LedgerError::MalformedCheckpoint(
                "a task-graph node needs an identity".into(),
            ));
        }
        node.validate_join_policy()?;
        if let Some(cycle) = self.cycle_for(project_id, &node.task_id, &node.dependencies)? {
            return Err(LedgerError::DependencyCycle {
                task_id: node.task_id.clone(),
                depends_on_task_id: cycle,
            });
        }
        let body = serde_json::to_string(node).map_err(json_encode_error)?;
        let mut connection = self.ledger.lock_connection();
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT INTO task_graph_nodes
                (project_id, task_id, phase_id, kind, status, assigned_worker,
                 failure_fingerprint, attempt_count, started_at, completed_at,
                 updated_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(project_id, task_id) DO UPDATE SET
               phase_id = excluded.phase_id,
               kind = excluded.kind,
               status = excluded.status,
               assigned_worker = excluded.assigned_worker,
               failure_fingerprint = excluded.failure_fingerprint,
               attempt_count = excluded.attempt_count,
               started_at = excluded.started_at,
               completed_at = excluded.completed_at,
               updated_at = excluded.updated_at,
               body = excluded.body",
            rusqlite::params![
                project_id,
                node.task_id,
                node.phase_id,
                node.kind.as_str(),
                node.status.as_str(),
                node.assigned_worker,
                node.failure_fingerprint,
                i64::from(node.attempt_count),
                node.started_at.map(|value| value as i64),
                node.completed_at.map(|value| value as i64),
                now_epoch() as i64,
                body,
            ],
        )?;
        transaction.execute(
            "DELETE FROM task_graph_edges WHERE project_id = ?1 AND to_task_id = ?2",
            rusqlite::params![project_id, node.task_id],
        )?;
        for dependency in &node.dependencies {
            transaction.execute(
                "INSERT OR IGNORE INTO task_graph_edges (project_id, from_task_id, to_task_id)
                 VALUES (?1, ?2, ?3)",
                rusqlite::params![project_id, dependency, node.task_id],
            )?;
        }
        append_event(
            &transaction,
            project_id,
            next_sequence(&transaction, project_id)?,
            "task_graph.node_upserted",
            Some(&node.task_id),
            &serde_json::json!({
                "kind": node.kind.as_str(),
                "status": node.status.as_str(),
                "dependencies": node.dependencies,
            }),
            now_epoch(),
        )?;
        transaction.commit()?;
        Ok(node.clone())
    }

    /// Read one node.
    pub fn node(&self, project_id: &str, task_id: &str) -> Result<Option<TaskNode>, LedgerError> {
        let connection = self.ledger.lock_connection();
        let body: Option<String> = connection
            .query_row(
                "SELECT body FROM task_graph_nodes WHERE project_id = ?1 AND task_id = ?2",
                rusqlite::params![project_id, task_id],
                |row| row.get(0),
            )
            .optional()?;
        body.map(|body| serde_json::from_str(&body).map_err(json_decode_error))
            .transpose()
    }

    /// Every node of a project, ordered by phase then identity.
    pub fn nodes_for_project(&self, project_id: &str) -> Result<Vec<TaskNode>, LedgerError> {
        let connection = self.ledger.lock_connection();
        let mut statement = connection.prepare(
            "SELECT body FROM task_graph_nodes WHERE project_id = ?1
             ORDER BY phase_id, task_id",
        )?;
        let rows =
            statement.query_map(rusqlite::params![project_id], |row| row.get::<_, String>(0))?;
        let mut nodes = Vec::new();
        for row in rows {
            nodes.push(serde_json::from_str(&row?).map_err(json_decode_error)?);
        }
        Ok(nodes)
    }

    /// Prerequisites of one node.
    pub fn dependencies(
        &self,
        project_id: &str,
        task_id: &str,
    ) -> Result<Vec<String>, LedgerError> {
        let connection = self.ledger.lock_connection();
        let mut statement = connection.prepare(
            "SELECT from_task_id FROM task_graph_edges
             WHERE project_id = ?1 AND to_task_id = ?2 ORDER BY from_task_id",
        )?;
        let rows = statement.query_map(rusqlite::params![project_id, task_id], |row| row.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Nodes that list `task_id` as a dependency: the children of the tree.
    pub fn dependents(&self, project_id: &str, task_id: &str) -> Result<Vec<String>, LedgerError> {
        let connection = self.ledger.lock_connection();
        let mut statement = connection.prepare(
            "SELECT to_task_id FROM task_graph_edges
             WHERE project_id = ?1 AND from_task_id = ?2 ORDER BY to_task_id",
        )?;
        let rows = statement.query_map(rusqlite::params![project_id, task_id], |row| row.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The number of nodes per status: the graph's status projection.
    pub fn status_counts(
        &self,
        project_id: &str,
    ) -> Result<BTreeMap<TaskNodeStatus, usize>, LedgerError> {
        let connection = self.ledger.lock_connection();
        let mut statement = connection.prepare(
            "SELECT status, COUNT(*) FROM task_graph_nodes
             WHERE project_id = ?1 GROUP BY status ORDER BY status",
        )?;
        let rows = statement.query_map(rusqlite::params![project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as usize))
        })?;
        let mut counts = BTreeMap::new();
        for row in rows {
            let (token, count) = row?;
            let status =
                TaskNodeStatus::parse(&token).ok_or_else(|| LedgerError::UnknownGraphToken {
                    field: "TaskNode.status".to_owned(),
                    token,
                })?;
            counts.insert(status, count);
        }
        Ok(counts)
    }

    /// Nodes whose dependencies are satisfied and that have not started.
    ///
    /// A dependency that is not in the graph is unsatisfied: the projection
    /// never assumes a missing prerequisite passed. Readiness honours the
    /// node's `joinPolicy` and `dependencyFailurePolicy`.
    pub fn ready_nodes(&self, project_id: &str) -> Result<Vec<TaskNode>, LedgerError> {
        let nodes = self.nodes_for_project(project_id)?;
        let by_id: BTreeMap<&str, &TaskNode> = nodes
            .iter()
            .map(|node| (node.task_id.as_str(), node))
            .collect();
        let mut ready = Vec::new();
        for node in &nodes {
            if !matches!(node.status, TaskNodeStatus::Pending | TaskNodeStatus::Ready) {
                continue;
            }
            let dependencies: Vec<Option<&TaskNode>> = node
                .dependencies
                .iter()
                .map(|dependency| by_id.get(dependency.as_str()).copied())
                .collect();
            let failed = dependencies.iter().any(|dependency| {
                dependency.is_some_and(|candidate| candidate.status == TaskNodeStatus::Failed)
            });
            if failed {
                match node.dependency_failure_policy {
                    DependencyFailurePolicy::Propagate | DependencyFailurePolicy::Escalate => {
                        continue;
                    }
                    DependencyFailurePolicy::Isolate => {}
                }
            }
            let considered: Vec<Option<&TaskNode>> =
                if failed && node.dependency_failure_policy == DependencyFailurePolicy::Isolate {
                    dependencies
                        .into_iter()
                        .filter(|dependency| {
                            !dependency
                                .is_some_and(|candidate| candidate.status == TaskNodeStatus::Failed)
                        })
                        .collect()
                } else {
                    dependencies
                };
            let satisfied = considered
                .iter()
                .filter(|dependency| {
                    dependency.is_some_and(|candidate| candidate.status.satisfies_dependency())
                })
                .count();
            let is_ready = match node.join_policy {
                JoinPolicy::All => satisfied == considered.len(),
                JoinPolicy::Any => satisfied >= 1,
                // A quorum is satisfiable exactly when the node declares a
                // threshold its own dependency list can reach and that many
                // dependencies have completed. A missing or out-of-range
                // threshold is a configuration error, never an implicit
                // "never" or "always" (TA §23.1).
                JoinPolicy::Quorum => match node.quorum_count {
                    Some(quorum) if quorum >= 1 && (quorum as usize) <= considered.len() => {
                        satisfied >= quorum as usize
                    }
                    _ => false,
                },
                JoinPolicy::Optional => true,
            };
            if is_ready {
                ready.push(node.clone());
            }
        }
        Ok(ready)
    }

    /// Move a node to `status`, recording the owner and failure fingerprint.
    pub fn set_status(
        &self,
        project_id: &str,
        task_id: &str,
        status: TaskNodeStatus,
        assigned_worker: Option<&str>,
        failure_fingerprint: Option<&str>,
    ) -> Result<TaskNode, LedgerError> {
        let mut node = self.node_or_err(project_id, task_id)?;
        if node.status.is_terminal() && node.status != status {
            return Err(LedgerError::TaskGraphNodeTerminal {
                project_id: project_id.to_owned(),
                task_id: task_id.to_owned(),
                status: node.status.as_str().to_owned(),
            });
        }
        if status == TaskNodeStatus::Completed {
            ensure_completion_evidence(project_id, task_id, &node, &[])?;
        }
        node.status = status;
        if let Some(worker) = assigned_worker {
            node.assigned_worker = Some(worker.to_owned());
        }
        if let Some(fingerprint) = failure_fingerprint {
            node.failure_fingerprint = Some(fingerprint.to_owned());
        }
        let now = now_epoch();
        if status == TaskNodeStatus::Running && node.started_at.is_none() {
            node.started_at = Some(now);
        }
        if status.is_terminal() {
            node.completed_at = Some(now);
        }
        self.upsert_node(project_id, &node)
    }

    /// Complete a node only when it carries evidence-bearing output.
    ///
    /// An empty `output_refs` is refused: a node marked complete without
    /// evidence is exactly what TA §23.1 forbids. Re-completing a completed
    /// node is idempotent.
    pub fn complete_node(
        &self,
        project_id: &str,
        task_id: &str,
        output_refs: &[String],
        completed_at: u64,
    ) -> Result<TaskNode, LedgerError> {
        let mut node = self.node_or_err(project_id, task_id)?;
        if node.status == TaskNodeStatus::Completed {
            return Ok(node);
        }
        ensure_completion_evidence(project_id, task_id, &node, output_refs)?;
        for reference in output_refs {
            if !node.output_refs.contains(reference) {
                node.output_refs.push(reference.clone());
            }
        }
        node.status = TaskNodeStatus::Completed;
        node.completed_at = Some(completed_at);
        self.upsert_node(project_id, &node)
    }

    fn node_or_err(&self, project_id: &str, task_id: &str) -> Result<TaskNode, LedgerError> {
        self.node(project_id, task_id)?
            .ok_or_else(|| LedgerError::TaskGraphNodeNotFound {
                project_id: project_id.to_owned(),
                task_id: task_id.to_owned(),
            })
    }

    /// The dependency that would close a cycle, if any.
    fn cycle_for(
        &self,
        project_id: &str,
        task_id: &str,
        dependencies: &[String],
    ) -> Result<Option<String>, LedgerError> {
        let connection = self.ledger.lock_connection();
        let mut statement = connection.prepare(
            "SELECT from_task_id, to_task_id FROM task_graph_edges WHERE project_id = ?1",
        )?;
        let rows = statement.query_map(rusqlite::params![project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let edges = rows.collect::<Result<Vec<_>, _>>()?;
        for dependency in dependencies {
            if dependency == task_id {
                return Ok(Some(dependency.clone()));
            }
            // Edges run prerequisite -> dependent. A cycle exists when the new
            // dependency already (transitively) depends on the node being
            // written, so walk the prerequisite chain backwards.
            let mut frontier = vec![dependency.clone()];
            let mut seen = std::collections::BTreeSet::new();
            while let Some(current) = frontier.pop() {
                if !seen.insert(current.clone()) {
                    continue;
                }
                for (from, to) in &edges {
                    if *to == current {
                        if from == task_id {
                            return Ok(Some(dependency.clone()));
                        }
                        frontier.push(from.clone());
                    }
                }
            }
        }
        Ok(None)
    }
}

/// The shared completion-evidence invariant: a node may reach `completed` only
/// when it carries at least one evidence-bearing output reference (TA §23.1).
fn ensure_completion_evidence(
    project_id: &str,
    task_id: &str,
    node: &TaskNode,
    output_refs: &[String],
) -> Result<(), LedgerError> {
    if node.output_refs.is_empty() && output_refs.is_empty() {
        return Err(LedgerError::NodeCompletionWithoutEvidence {
            project_id: project_id.to_owned(),
            task_id: task_id.to_owned(),
        });
    }
    Ok(())
}

use rusqlite::OptionalExtension;

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str) -> TaskNode {
        TaskNode::new(id, "phase-1", TaskNodeKind::WorkerTask, id, 3)
    }

    #[test]
    fn nodes_and_edges_survive_and_project_as_a_tree() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "goal", "goal").expect("task");
        let store = TaskGraphStore::new(&ledger);
        let goal = TaskNode::new("goal", "phase-1", TaskNodeKind::Goal, "goal", 1);
        store.upsert_node("p", &goal).expect("goal");
        let mut child = node("child");
        child.dependencies = vec!["goal".to_owned()];
        store.upsert_node("p", &child).expect("child");
        let mut grandchild = node("grandchild");
        grandchild.dependencies = vec!["child".to_owned()];
        store.upsert_node("p", &grandchild).expect("grandchild");

        assert_eq!(store.dependents("p", "goal").expect("children"), ["child"]);
        assert_eq!(
            store.dependencies("p", "grandchild").expect("deps"),
            ["child"]
        );
        let counts = store.status_counts("p").expect("counts");
        assert_eq!(counts.get(&TaskNodeStatus::Pending), Some(&3));
    }

    #[test]
    fn a_dependency_cycle_is_rejected() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "a", "goal").expect("task");
        let store = TaskGraphStore::new(&ledger);
        let mut a = node("a");
        a.dependencies = vec!["b".to_owned()];
        store.upsert_node("p", &a).expect("a");
        let mut b = node("b");
        b.dependencies = vec!["a".to_owned()];
        let error = store.upsert_node("p", &b).expect_err("cycle");
        assert!(matches!(error, LedgerError::DependencyCycle { .. }));
    }

    #[test]
    fn a_node_completes_only_with_evidence() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "n", "goal").expect("task");
        let store = TaskGraphStore::new(&ledger);
        store.upsert_node("p", &node("n")).expect("node");
        let error = store
            .complete_node("p", "n", &[], 10)
            .expect_err("no evidence");
        assert!(matches!(
            error,
            LedgerError::NodeCompletionWithoutEvidence { .. }
        ));
        let completed = store
            .complete_node("p", "n", &["ev-1".to_owned()], 10)
            .expect("evidence");
        assert_eq!(completed.status, TaskNodeStatus::Completed);
        assert_eq!(completed.output_refs, ["ev-1"]);
        // Idempotent re-completion.
        assert_eq!(
            store.complete_node("p", "n", &[], 11).expect("repeat"),
            completed
        );
    }

    #[test]
    fn ready_nodes_require_every_dependency_to_be_completed() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "root", "goal").expect("task");
        let store = TaskGraphStore::new(&ledger);
        store
            .upsert_node(
                "p",
                &TaskNode::new("root", "ph", TaskNodeKind::Goal, "root", 1),
            )
            .expect("root");
        let mut child = node("child");
        child.dependencies = vec!["root".to_owned()];
        store.upsert_node("p", &child).expect("child");
        assert_eq!(
            store.ready_nodes("p").expect("ready"),
            vec![store.node("p", "root").expect("root").expect("root")]
        );
        store
            .complete_node("p", "root", &["ev-root".to_owned()], 5)
            .expect("complete root");
        let ready = store.ready_nodes("p").expect("ready");
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].task_id, "child");
    }

    #[test]
    fn set_status_completed_requires_evidence_like_complete_node() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "n", "goal").expect("task");
        let store = TaskGraphStore::new(&ledger);
        store.upsert_node("p", &node("n")).expect("node");

        let error = store
            .set_status("p", "n", TaskNodeStatus::Completed, None, None)
            .expect_err("completed without output refs");
        assert!(matches!(
            error,
            LedgerError::NodeCompletionWithoutEvidence { .. }
        ));
        assert_eq!(
            store.node("p", "n").expect("node").expect("node").status,
            TaskNodeStatus::Pending
        );

        let completed = store
            .complete_node("p", "n", &["ev-1".to_owned()], 10)
            .expect("evidence-bearing completion");
        assert_eq!(completed.status, TaskNodeStatus::Completed);
        assert_eq!(completed.output_refs, ["ev-1"]);

        let mut with_refs = node("m");
        with_refs.output_refs = vec!["ev-2".to_owned()];
        store.upsert_node("p", &with_refs).expect("node with refs");
        let done = store
            .set_status("p", "m", TaskNodeStatus::Completed, None, None)
            .expect("a node that already carries evidence may complete");
        assert_eq!(done.status, TaskNodeStatus::Completed);

        let terminal = store
            .set_status("p", "m", TaskNodeStatus::Failed, None, None)
            .expect_err("a terminal node cannot change status");
        assert!(matches!(
            terminal,
            LedgerError::TaskGraphNodeTerminal { .. }
        ));
    }

    fn ready_ids(store: &TaskGraphStore<'_>, project_id: &str) -> Vec<String> {
        let mut ids: Vec<String> = store
            .ready_nodes(project_id)
            .expect("ready")
            .into_iter()
            .map(|node| node.task_id)
            .collect();
        ids.sort();
        ids
    }

    #[test]
    fn ready_nodes_honour_any_policy() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "a", "goal").expect("task");
        let store = TaskGraphStore::new(&ledger);
        store.upsert_node("p", &node("a")).expect("a");
        store.upsert_node("p", &node("b")).expect("b");
        let mut child = node("child-any");
        child.dependencies = vec!["a".to_owned(), "b".to_owned()];
        child.join_policy = JoinPolicy::Any;
        store.upsert_node("p", &child).expect("child");
        assert!(!ready_ids(&store, "p").contains(&"child-any".to_owned()));

        store
            .complete_node("p", "a", &["ev-a".to_owned()], 5)
            .expect("complete a");
        assert!(ready_ids(&store, "p").contains(&"child-any".to_owned()));
    }

    #[test]
    fn ready_nodes_honour_optional_policy() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "dep", "goal").expect("task");
        let store = TaskGraphStore::new(&ledger);
        store.upsert_node("p", &node("dep")).expect("dep");
        let mut child = node("child-optional");
        child.dependencies = vec!["dep".to_owned()];
        child.join_policy = JoinPolicy::Optional;
        store.upsert_node("p", &child).expect("child");
        assert!(ready_ids(&store, "p").contains(&"child-optional".to_owned()));
    }

    #[test]
    fn ready_nodes_honour_a_quorum_threshold() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "a", "goal").expect("task");
        let store = TaskGraphStore::new(&ledger);
        for id in ["a", "b", "c"] {
            store.upsert_node("p", &node(id)).expect("dependency");
        }
        let mut child = node("child-quorum");
        child.dependencies = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
        child.join_policy = JoinPolicy::Quorum;
        child.quorum_count = Some(2);
        store.upsert_node("p", &child).expect("child");

        // Below the threshold the join is unsatisfied.
        store
            .complete_node("p", "a", &["ev-a".to_owned()], 5)
            .expect("complete a");
        assert!(!ready_ids(&store, "p").contains(&"child-quorum".to_owned()));

        // At the threshold it is satisfied even with a dependency outstanding.
        store
            .complete_node("p", "b", &["ev-b".to_owned()], 5)
            .expect("complete b");
        assert!(ready_ids(&store, "p").contains(&"child-quorum".to_owned()));
    }

    #[test]
    fn an_invalid_quorum_configuration_is_refused() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "a", "goal").expect("task");
        let store = TaskGraphStore::new(&ledger);
        for id in ["a", "b"] {
            store.upsert_node("p", &node(id)).expect("dependency");
        }

        // A QUORUM join with no threshold would never be ready.
        let mut missing = node("child-missing");
        missing.dependencies = vec!["a".to_owned(), "b".to_owned()];
        missing.join_policy = JoinPolicy::Quorum;
        let error = store
            .upsert_node("p", &missing)
            .expect_err("a quorum needs a threshold");
        assert!(
            matches!(error, LedgerError::InvalidQuorumCount { ref task_id, quorum_count: 0, dependencies: 2, .. } if task_id == "child-missing"),
            "{error:?}"
        );

        // A threshold above the dependency count would block the node forever.
        let mut unreachable = node("child-unreachable");
        unreachable.dependencies = vec!["a".to_owned(), "b".to_owned()];
        unreachable.join_policy = JoinPolicy::Quorum;
        unreachable.quorum_count = Some(3);
        let error = store
            .upsert_node("p", &unreachable)
            .expect_err("the threshold must be reachable");
        assert!(
            matches!(
                error,
                LedgerError::InvalidQuorumCount {
                    quorum_count: 3,
                    ..
                }
            ),
            "{error:?}"
        );

        // A threshold on a non-quorum join is dead configuration.
        let mut dead = node("child-dead");
        dead.dependencies = vec!["a".to_owned()];
        dead.quorum_count = Some(1);
        let error = store
            .upsert_node("p", &dead)
            .expect_err("a threshold needs a QUORUM join");
        assert!(
            matches!(error, LedgerError::InvalidQuorumCount { .. }),
            "{error:?}"
        );

        // Nothing was written for a refused node.
        assert!(store.node("p", "child-missing").expect("node").is_none());
    }

    #[test]
    fn failed_dependency_is_handled_by_dependency_failure_policy() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "failed", "goal").expect("task");
        let store = TaskGraphStore::new(&ledger);
        store.upsert_node("p", &node("failed")).expect("failed");
        store.upsert_node("p", &node("done")).expect("done");
        store
            .set_status(
                "p",
                "failed",
                TaskNodeStatus::Failed,
                None,
                Some("failure:compile"),
            )
            .expect("failed");
        store
            .complete_node("p", "done", &["ev-done".to_owned()], 5)
            .expect("complete done");

        for (id, policy) in [
            ("child-propagate", DependencyFailurePolicy::Propagate),
            ("child-isolate", DependencyFailurePolicy::Isolate),
            ("child-escalate", DependencyFailurePolicy::Escalate),
        ] {
            let mut child = node(id);
            child.dependencies = vec!["failed".to_owned(), "done".to_owned()];
            child.dependency_failure_policy = policy;
            store.upsert_node("p", &child).expect("child");
        }

        let ready = ready_ids(&store, "p");
        assert!(!ready.contains(&"child-propagate".to_owned()));
        assert!(ready.contains(&"child-isolate".to_owned()));
        assert!(!ready.contains(&"child-escalate".to_owned()));
    }

    #[test]
    fn tokens_round_trip() {
        for kind in TaskNodeKind::ALL {
            assert_eq!(TaskNodeKind::parse(kind.as_str()), Some(kind));
        }
        for status in TaskNodeStatus::ALL {
            assert_eq!(TaskNodeStatus::parse(status.as_str()), Some(status));
        }
        for policy in JoinPolicy::ALL {
            assert_eq!(JoinPolicy::parse(policy.as_str()), Some(policy));
        }
        for policy in DependencyFailurePolicy::ALL {
            assert_eq!(
                DependencyFailurePolicy::parse(policy.as_str()),
                Some(policy)
            );
        }
        for policy in StaleOutcomePolicy::ALL {
            assert_eq!(StaleOutcomePolicy::parse(policy.as_str()), Some(policy));
        }
    }
}
