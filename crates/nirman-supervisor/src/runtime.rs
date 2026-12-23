//! The supervisor's durable execution service and startup rehydration
//! (TA §7.1, §7.2, §45, §57.4; milestones M25, M34, M35).
//!
//! Two pieces live here:
//!
//! - **Startup rehydration.** After a crash, reboot, or restart the supervisor
//!   reconciles what it owned: interrupted tasks are proposed back into
//!   recovery, expired worker leases are fenced with a higher epoch, stale task
//!   claims are released, unknown external effects enter reconciliation, and
//!   committed-but-unspawned launch intents are reported so nothing is launched
//!   twice. Terminal, device, and preview state have no table in this tree's
//!   ledger, so the only durable source is the event stream; the newest event
//!   of each family is reported as the last known record.
//! - **The execution tick.** One deterministic, idempotent runtime tick per
//!   project. Its identity is the *dispatchable frontier* (ready tasks, live
//!   leases, claims) rather than the event revision, so a restart at the same
//!   frontier replays the stored decision instead of charging fair-share
//!   runtime a second time. The tick selects work across projects through the
//!   fair-share scheduler; it launches nothing.

use nirman_control_plane::{
    BackgroundContinuityRecord, EventRecord, FairShareConfig, FairShareScheduler, Ledger,
    LedgerError, ReconciliationState, RuntimeLoop, RuntimeTickDecision, RuntimeTickInput,
    TaskClaim, TaskRecord, WorkerLeaseReclaim, WorkerRunRecord,
};
use nirman_domain::lifecycle::{ProductLifecycleState, TaskExecutionState};
use sha2::{Digest, Sha256};

/// The version of the runtime configuration that participates in a tick
/// identity. A configuration change is a new snapshot, not a replay.
pub const RUNTIME_CONFIG_VERSION: u64 = 1;

/// The global worker bound a tick may select per call (TA §7.2 default).
pub const DEFAULT_MAX_LAUNCHES: usize = 8;

/// How long a task claim may go unrenewed before a tick reclaims it.
pub const DEFAULT_CLAIM_STALE_SECONDS: u64 = 600;

/// The current time, epoch seconds.
pub fn now_epoch_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

/// What rehydration found for one durable dimension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DimensionRecord {
    /// No durable event of this family exists yet.
    NoDurableRecord,
    /// The newest durable event of the family, replayed as the last known
    /// record.
    LastDurableEvent {
        /// Owning project.
        project_id: String,
        /// Event sequence.
        sequence: u64,
        /// Event type.
        event_type: String,
        /// Record time, epoch seconds.
        recorded_at: u64,
    },
}

impl DimensionRecord {
    /// A one-line projection of the record.
    pub fn summary(&self) -> serde_json::Value {
        match self {
            Self::NoDurableRecord => serde_json::Value::String("NO_DURABLE_RECORD".to_owned()),
            Self::LastDurableEvent {
                project_id,
                sequence,
                event_type,
                recorded_at,
            } => serde_json::json!({
                "projectId": project_id,
                "sequence": sequence,
                "eventType": event_type,
                "recordedAt": recorded_at,
            }),
        }
    }
}

/// The event families whose durable record is the event stream.
///
/// TA §45.2 requires "terminal and process health" and "preview and device"
/// event families, but this tree's SQLite ledger has no `terminal_sessions`,
/// `preview_revisions`, or `device_profiles` table (TA §57.5 names them as
/// future storage). The event stream is therefore the only durable record
/// these dimensions have, and the newest event of a family is what a restart
/// can honestly rehydrate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupDimension {
    /// Terminal and process health.
    Terminals,
    /// Emulator and device availability.
    Devices,
    /// Preview revisions and promotion.
    Previews,
}

impl StartupDimension {
    /// Every dimension, in report order.
    pub const ALL: [Self; 3] = [Self::Terminals, Self::Devices, Self::Previews];

    /// The stable report token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Terminals => "terminals",
            Self::Devices => "devices",
            Self::Previews => "previews",
        }
    }

    /// Whether an event type belongs to this family.
    fn matches(self, event_type: &str) -> bool {
        let event_type = event_type.to_ascii_lowercase();
        let prefixed = |prefix: &str| {
            event_type == prefix
                || event_type.starts_with(&format!("{prefix}."))
                || event_type.contains(&format!(".{prefix}"))
                || event_type.contains(&format!(".{prefix}."))
        };
        match self {
            Self::Terminals => prefixed("terminal"),
            Self::Devices => prefixed("device") || prefixed("emulator"),
            Self::Previews => prefixed("preview"),
        }
    }
}

/// The three event-derived dimension records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupDimensions {
    /// Terminal and process health.
    pub terminals: DimensionRecord,
    /// Emulator and device availability.
    pub devices: DimensionRecord,
    /// Preview revisions and promotion.
    pub previews: DimensionRecord,
}

impl StartupDimensions {
    /// The record for one dimension.
    pub fn record(&self, dimension: StartupDimension) -> &DimensionRecord {
        match dimension {
            StartupDimension::Terminals => &self.terminals,
            StartupDimension::Devices => &self.devices,
            StartupDimension::Previews => &self.previews,
        }
    }

    /// A field-per-dimension projection.
    pub fn summary(&self) -> serde_json::Value {
        let mut summary = serde_json::Map::new();
        for dimension in StartupDimension::ALL {
            summary.insert(
                dimension.as_str().to_owned(),
                self.record(dimension).summary(),
            );
        }
        serde_json::Value::Object(summary)
    }
}

/// What one startup rehydration reconciled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RehydrationReport {
    /// Non-terminal tasks, each returned to its durable state (a `RUNNING`
    /// task is now `RECOVERING`).
    pub interrupted_tasks: Vec<TaskRecord>,
    /// Expired worker leases, each fenced with a higher epoch.
    pub reclaimed_leases: Vec<WorkerLeaseReclaim>,
    /// Stale task claims, released.
    pub reclaimed_claims: Vec<TaskClaim>,
    /// Committed launch intents that have no spawned process yet. Each already
    /// holds a lease, so the next dispatch must adopt it, never mint another.
    pub pending_launches: Vec<WorkerRunRecord>,
    /// External effects moved from `UNKNOWN` to `RECONCILING`.
    pub reconciled_effects: usize,
    /// The event-derived dimension records.
    pub dimensions: StartupDimensions,
}

impl RehydrationReport {
    /// Whether anything needed reconciliation.
    pub fn is_empty(&self) -> bool {
        self.interrupted_tasks.is_empty()
            && self.reclaimed_leases.is_empty()
            && self.reclaimed_claims.is_empty()
            && self.pending_launches.is_empty()
            && self.reconciled_effects == 0
    }

    /// A safe summary for a durable event or a log line.
    pub fn summary(&self) -> serde_json::Value {
        serde_json::json!({
            "interruptedTasks": self.interrupted_tasks.len(),
            "reclaimedLeases": self.reclaimed_leases.len(),
            "reclaimedClaims": self.reclaimed_claims.len(),
            "pendingLaunches": self.pending_launches.len(),
            "reconciledEffects": self.reconciled_effects,
            "dimensions": self.dimensions.summary(),
        })
    }

    /// The same summary restricted to one project's records.
    fn summary_for(&self, project_id: &str) -> serde_json::Value {
        let interrupted = self
            .interrupted_tasks
            .iter()
            .filter(|task| task.project_id == project_id)
            .count();
        let leases = self
            .reclaimed_leases
            .iter()
            .filter(|reclaim| reclaim.lease.project_id == project_id)
            .count();
        let claims = self
            .reclaimed_claims
            .iter()
            .filter(|claim| claim.project_id == project_id)
            .count();
        let launches = self
            .pending_launches
            .iter()
            .filter(|launch| launch.project_id == project_id)
            .count();
        let dimension = |record: &DimensionRecord| match record {
            DimensionRecord::NoDurableRecord => serde_json::Value::Null,
            DimensionRecord::LastDurableEvent {
                project_id: owner,
                sequence,
                event_type,
                ..
            } if owner.as_str() == project_id => serde_json::json!({
                "sequence": sequence,
                "eventType": event_type,
            }),
            DimensionRecord::LastDurableEvent { .. } => serde_json::Value::Null,
        };
        serde_json::json!({
            "interruptedTasks": interrupted,
            "reclaimedLeases": leases,
            "reclaimedClaims": claims,
            "pendingLaunches": launches,
            "terminals": dimension(&self.dimensions.terminals),
            "devices": dimension(&self.dimensions.devices),
            "previews": dimension(&self.dimensions.previews),
        })
    }
}

/// The runtime configuration shared by rehydration and ticking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeService {
    /// Fair-share configuration (TA §7.2).
    pub fair: FairShareConfig,
    /// The configuration version in every tick identity.
    pub config_version: u64,
    /// The global worker bound per tick.
    pub max_launches: usize,
    /// How long a claim may go unrenewed before a tick reclaims it.
    pub claim_stale_seconds: u64,
}

impl Default for RuntimeService {
    fn default() -> Self {
        Self {
            fair: FairShareConfig::default(),
            config_version: RUNTIME_CONFIG_VERSION,
            max_launches: DEFAULT_MAX_LAUNCHES,
            claim_stale_seconds: DEFAULT_CLAIM_STALE_SECONDS,
        }
    }
}

impl RuntimeService {
    /// Rehydrate everything the supervisor owned before the restart.
    ///
    /// Interrupted tasks are moved back into recovery by the recovery
    /// authority, expired leases are fenced, stale claims are released,
    /// unknown effects enter reconciliation, and the remaining dimensions are
    /// read from the durable event stream. Nothing is resumed from memory.
    pub fn rehydrate(&self, ledger: &Ledger, now: u64) -> Result<RehydrationReport, LedgerError> {
        let reconciled_effects = ledger.scan_external_effects_for_reconciliation()?.len();
        let outcome = RuntimeLoop::new(ledger, self.fair)
            .resume_after_restart(now, now.saturating_sub(self.claim_stale_seconds))?;
        let pending_launches = ledger.pending_worker_launches()?;
        let dimensions = latest_dimensions(ledger)?;
        Ok(RehydrationReport {
            interrupted_tasks: outcome.resumed_tasks,
            reclaimed_leases: outcome.reclaimed_leases,
            reclaimed_claims: outcome.reclaimed_claims,
            pending_launches,
            reconciled_effects,
            dimensions,
        })
    }

    /// Record the rehydration on each project's durable stream.
    ///
    /// TA §57.4's recovery scan ends by emitting recovery stream events. The
    /// event carries counts only, never workspace content or secrets. A project
    /// with nothing to reconcile still gets the event, because the restart
    /// itself is a continuity fact a reconnecting UI must be able to observe.
    pub fn record_rehydration(
        &self,
        ledger: &Ledger,
        report: &RehydrationReport,
        now: u64,
    ) -> Result<Vec<u64>, LedgerError> {
        let mut sequences = Vec::new();
        for project_id in ledger.projects_with_tasks()? {
            let sequence = ledger.record_event(
                &project_id,
                "runtime.rehydrated",
                None,
                serde_json::json!({
                    "recordedAt": now,
                    "configVersion": self.config_version,
                    "summary": report.summary_for(&project_id),
                }),
            )?;
            sequences.push(sequence);
        }
        Ok(sequences)
    }

    /// The dispatchable frontier of one project.
    ///
    /// Sorted identities only, so two reads of the same durable state always
    /// produce the same string regardless of map order or arrival order.
    pub fn frontier(&self, ledger: &Ledger, project_id: &str) -> Result<String, LedgerError> {
        let mut ready = ledger.ready_tasks(project_id)?;
        ready.sort_unstable();
        let mut leases: Vec<String> = Vec::new();
        for task in ledger.tasks_for_project(project_id)? {
            if let Some(lease) = ledger.active_worker_lease(&task.task_id)? {
                leases.push(format!("{}:{}", lease.lease_id, lease.lease_epoch));
            }
        }
        leases.sort_unstable();
        let mut claims: Vec<String> = Vec::new();
        for task_id in &ready {
            if let Some(claim) = ledger.task_claim(task_id)? {
                claims.push(format!("{}:{}", claim.task_id, claim.claim_token));
            }
        }
        claims.sort_unstable();
        Ok(format!(
            "ready={};leases={};claims={}",
            ready.join(","),
            leases.join(","),
            claims.join(",")
        ))
    }

    /// The idempotency identity of a tick at one frontier.
    ///
    /// Derived from durable state, not from wall-clock time or process
    /// identity, so the same frontier after a restart is the same tick.
    pub fn tick_key(&self, project_id: &str, frontier: &str) -> String {
        let digest = Sha256::digest(frontier.as_bytes());
        let mut hex = String::with_capacity(digest.len() * 2);
        for byte in digest {
            use std::fmt::Write as _;
            let _ = write!(hex, "{byte:02x}");
        }
        format!("tick:{project_id}:{}:{hex}", self.config_version)
    }

    /// Run one idempotent tick for `project_id`.
    ///
    /// A repeated frontier returns the stored decision with `replayed = true`
    /// and reclaims, selects, and charges nothing a second time.
    pub fn tick_project(
        &self,
        ledger: &Ledger,
        project_id: &str,
        now: u64,
    ) -> Result<RuntimeTickDecision, LedgerError> {
        let frontier = self.frontier(ledger, project_id)?;
        let input = RuntimeTickInput {
            tick_key: self.tick_key(project_id, &frontier),
            project_id: Some(project_id.to_owned()),
            event_watermark: ledger.projection_revision(project_id)?,
            scheduler_config_version: self.config_version,
            max_launches: self.max_launches,
            stale_claim_before: now.saturating_sub(self.claim_stale_seconds),
            now,
        };
        let decision = RuntimeLoop::new(ledger, self.fair).tick(&input)?;
        if !decision.replayed {
            self.project_continuity(ledger, project_id, &decision, now)?;
        }
        Ok(decision)
    }

    /// Project the durable continuity state of every task in the project.
    ///
    /// The projection is derived from the task rows and live worker leases the
    /// tick just read. Writing it never changes task, evidence, preview,
    /// artifact, promotion, or completion truth.
    fn project_continuity(
        &self,
        ledger: &Ledger,
        project_id: &str,
        decision: &RuntimeTickDecision,
        now: u64,
    ) -> Result<(), LedgerError> {
        for task in ledger.tasks_for_project(project_id)? {
            let continuity_id = format!("continuity:{}", task.task_id);
            let existing = ledger.continuity_projection(&continuity_id)?;
            let version = existing.as_ref().map_or(1, |record| record.state_version);
            let lifecycle_ref = format!("task-lifecycle:{}:r{}", task.task_id, task.revision);
            let mut record = BackgroundContinuityRecord::new(
                &continuity_id,
                &task.project_id,
                &task.task_id,
                "supervisor:local",
                "windows-session:local",
                &lifecycle_ref,
                now,
            );
            record.state_version = version;
            record.last_durable_event_id = decision.output_event_sequence;
            record.evidence_status = if task.state == TaskExecutionState::Completed {
                "PRESENT"
            } else {
                "NOT_COLLECTED"
            }
            .to_owned();
            if let Some(lease) = ledger.active_worker_lease(&task.task_id)? {
                record.lease_reference = Some(lease.lease_id);
                record.fencing_token = Some(lease.lease_epoch);
            }
            let product_lifecycle = match task.state {
                TaskExecutionState::Queued | TaskExecutionState::Planning => {
                    ProductLifecycleState::Planning
                }
                TaskExecutionState::Ready
                | TaskExecutionState::Running
                | TaskExecutionState::WaitingResource
                | TaskExecutionState::Paused => ProductLifecycleState::Implementing,
                TaskExecutionState::WaitingApproval | TaskExecutionState::Escalated => {
                    ProductLifecycleState::UserRequired
                }
                TaskExecutionState::Recovering
                | TaskExecutionState::FailedRetryable
                | TaskExecutionState::Reconciling => ProductLifecycleState::Recovering,
                TaskExecutionState::Validating => ProductLifecycleState::Validating,
                TaskExecutionState::CancelRequested => ProductLifecycleState::Cancelled,
                TaskExecutionState::Completed => ProductLifecycleState::Completed,
            };
            if task.state == TaskExecutionState::Reconciling {
                record.continuity_dimensions.reconciliation_state = ReconciliationState::Required;
            }
            record.recompute(
                product_lifecycle,
                task.state == TaskExecutionState::Completed,
                now,
            );
            if matches!(
                task.state,
                TaskExecutionState::Recovering
                    | TaskExecutionState::FailedRetryable
                    | TaskExecutionState::Reconciling
            ) {
                record.interruption_cause = Some(format!("task:{}", task.state.as_str()));
            }
            ledger.save_continuity_projection(&record)?;
        }
        Ok(())
    }

    /// Run one tick per project, most deserving first (TA §7.2).
    ///
    /// Every project is ticked under its own identity, so one project's
    /// decision is never recorded against another and no project starves
    /// another: the fair-share rank only decides the order.
    pub fn tick_all(
        &self,
        ledger: &Ledger,
        now: u64,
    ) -> Result<Vec<RuntimeTickDecision>, LedgerError> {
        let ranked = FairShareScheduler::new(ledger, self.fair).rank(now)?;
        let mut decisions = Vec::new();
        for project_id in ranked {
            decisions.push(self.tick_project(ledger, &project_id, now)?);
        }
        Ok(decisions)
    }
}

/// The newest event of each event-derived dimension across all projects.
pub fn latest_dimensions(ledger: &Ledger) -> Result<StartupDimensions, LedgerError> {
    let mut latest: [Option<EventRecord>; 3] = [None, None, None];
    for project_id in ledger.projects_with_tasks()? {
        for event in ledger.events_after(&project_id, 0)? {
            for (index, dimension) in StartupDimension::ALL.into_iter().enumerate() {
                if dimension.matches(&event.event_type)
                    && latest[index]
                        .as_ref()
                        .is_none_or(|current| event.sequence > current.sequence)
                {
                    latest[index] = Some(event.clone());
                }
            }
        }
    }
    let record = |event: Option<EventRecord>| match event {
        None => DimensionRecord::NoDurableRecord,
        Some(event) => DimensionRecord::LastDurableEvent {
            project_id: event.project_id,
            sequence: event.sequence,
            event_type: event.event_type,
            recorded_at: event.recorded_at,
        },
    };
    let [terminals, devices, previews] = latest;
    Ok(StartupDimensions {
        terminals: record(terminals),
        devices: record(devices),
        previews: record(previews),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_control_plane::{TaskScheduler, WorkerLaunchIntentRecord};

    fn ledger() -> Ledger {
        Ledger::open_in_memory().expect("in-memory ledger")
    }

    fn intent(task_id: &str) -> WorkerLaunchIntentRecord {
        WorkerLaunchIntentRecord {
            worker_run_id: format!("run-{task_id}"),
            task_id: task_id.to_owned(),
            node_id: "node-1".to_owned(),
            workspace: "C:/workspace".to_owned(),
            role: "IMPLEMENTATION_WORKER".to_owned(),
            execution_profile: "workspace-write".to_owned(),
            model_profile_id: "profile-a".to_owned(),
            pipe_name: "nirman-worker-lease-1".to_owned(),
            executable_path: "C:/nirman/NirmanWorker.exe".to_owned(),
            executable_version: "0.1.0".to_owned(),
            lease_duration_seconds: 60,
            resource_snapshot: None,
        }
    }

    #[test]
    fn rehydration_returns_interrupted_tasks_to_recovery() {
        let ledger = ledger();
        TaskScheduler::new(&ledger)
            .start("project-a", "task-1", "goal")
            .expect("start");
        let service = RuntimeService::default();
        let report = service.rehydrate(&ledger, 1_000).expect("rehydrate");
        assert_eq!(report.interrupted_tasks.len(), 1);
        assert_eq!(
            ledger.task("task-1").expect("task").expect("present").state,
            nirman_domain::lifecycle::TaskExecutionState::Recovering
        );
        assert_eq!(
            report.dimensions.terminals,
            DimensionRecord::NoDurableRecord
        );
    }

    #[test]
    fn rehydration_fences_an_expired_lease_and_reports_a_pending_launch() {
        let ledger = ledger();
        TaskScheduler::new(&ledger)
            .start("project-a", "task-1", "goal")
            .expect("start");
        let lease = ledger
            .persist_worker_launch_intent_at(&intent("task-1"), 1_000)
            .expect("intent");
        assert_eq!(
            lease.assignment_status,
            nirman_control_plane::WorkerAssignmentStatus::Assigned
        );
        assert_eq!(ledger.pending_worker_launches().expect("pending").len(), 1);

        let service = RuntimeService::default();
        // The lease was minted at 1_000 with the intent's duration; a later
        // time is past its expiry.
        let report = service.rehydrate(&ledger, 10_000).expect("rehydrate");
        assert_eq!(report.reclaimed_leases.len(), 1);
        assert_eq!(report.reclaimed_leases[0].lease.lease_id, lease.lease_id);
        assert!(report.reclaimed_leases[0].fenced_lease_epoch > lease.lease_epoch);
        assert_eq!(report.pending_launches.len(), 0, "the run was reclaimed");
    }

    #[test]
    fn rehydration_records_one_event_per_project() {
        let ledger = ledger();
        for project in ["project-a", "project-b"] {
            TaskScheduler::new(&ledger)
                .start(project, &format!("task-{project}"), "goal")
                .expect("start");
        }
        let service = RuntimeService::default();
        let report = service.rehydrate(&ledger, 1_000).expect("rehydrate");
        let sequences = service
            .record_rehydration(&ledger, &report, 1_000)
            .expect("record");
        assert_eq!(sequences.len(), 2);
        for project in ["project-a", "project-b"] {
            let events = ledger.events_after(project, 0).expect("events");
            let rehydrated: Vec<_> = events
                .iter()
                .filter(|event| event.event_type == "runtime.rehydrated")
                .collect();
            assert_eq!(rehydrated.len(), 1);
            assert_eq!(rehydrated[0].payload["summary"]["interruptedTasks"], 1);
        }
    }

    #[test]
    fn a_tick_at_one_frontier_is_idempotent() {
        let ledger = ledger();
        ledger
            .create_task("project-a", "task-1", "goal")
            .expect("task");
        let service = RuntimeService::default();
        let first = service
            .tick_project(&ledger, "project-a", 1_000)
            .expect("tick");
        assert!(!first.replayed);
        assert_eq!(first.selected_tasks, ["task-1"]);

        let second = service
            .tick_project(&ledger, "project-a", 1_000)
            .expect("tick");
        assert!(second.replayed, "the same frontier replays");
        assert_eq!(second.selected_tasks, first.selected_tasks);
        assert_eq!(
            second.output_event_sequence, first.output_event_sequence,
            "a replay records no second event"
        );
    }

    #[test]
    fn a_tick_projects_continuity_and_survives_reopen() {
        let path = std::env::temp_dir().join(format!(
            "nirman-continuity-{}-{}.db",
            std::process::id(),
            now_epoch_seconds()
        ));
        let _ = std::fs::remove_file(&path);
        let decision = {
            let ledger = Ledger::open(&path).expect("file ledger");
            ledger
                .create_task("project-a", "task-1", "goal")
                .expect("task");
            let service = RuntimeService::default();
            let decision = service
                .tick_project(&ledger, "project-a", 1_000)
                .expect("tick");
            assert!(!decision.replayed);
            let projected = ledger
                .continuity_projections_for_task("project-a", "task-1")
                .expect("projection");
            assert_eq!(projected.len(), 1);
            assert!(projected[0].state_version >= 2);
            assert_eq!(
                projected[0].last_durable_event_id,
                decision.output_event_sequence
            );
            let events = ledger.events_after("project-a", 0).expect("events");
            assert!(
                events
                    .iter()
                    .any(|event| event.event_type == "continuity.projected")
            );
            decision
        };
        let reopened = Ledger::open(&path).expect("reopen");
        let projected = reopened
            .continuity_projections_for_task("project-a", "task-1")
            .expect("projection");
        assert_eq!(projected.len(), 1);
        assert_eq!(
            projected[0].last_durable_event_id,
            decision.output_event_sequence
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_changed_frontier_is_a_new_tick() {
        let ledger = ledger();
        ledger
            .create_task("project-a", "task-1", "goal")
            .expect("task");
        let service = RuntimeService::default();
        let first = service
            .tick_project(&ledger, "project-a", 1_000)
            .expect("tick");
        assert!(!first.replayed);
        // Claiming the task changes the frontier (and removes it from ready).
        assert!(
            ledger
                .claim_task("task-1", "worker-a")
                .expect("claim")
                .is_some()
        );
        let second = service
            .tick_project(&ledger, "project-a", 1_000)
            .expect("tick");
        assert!(!second.replayed);
        assert!(second.selected_tasks.is_empty());
    }

    #[test]
    fn projects_are_ticked_under_their_own_identity() {
        let ledger = ledger();
        ledger
            .create_task("project-a", "task-a", "goal")
            .expect("task");
        ledger
            .create_task("project-b", "task-b", "goal")
            .expect("task");
        let service = RuntimeService::default();
        let decisions = service.tick_all(&ledger, 1_000).expect("ticks");
        assert_eq!(decisions.len(), 2);
        let selected: Vec<&str> = decisions
            .iter()
            .flat_map(|decision| decision.selected_tasks.iter().map(String::as_str))
            .collect();
        assert_eq!(selected, ["task-a", "task-b"]);
        // Each project's recorded decision selects only that project's task:
        // a tick is recorded against the project it decided for.
        for project in ["project-a", "project-b"] {
            let events = ledger.events_after(project, 0).expect("events");
            let tick = events
                .iter()
                .find(|event| event.event_type == "runtime.tick")
                .unwrap_or_else(|| panic!("{project} has its decision"));
            let selected = tick.payload["selectedTasks"]
                .as_array()
                .expect("selected tasks");
            assert_eq!(selected.len(), 1, "{project}: {tick:?}");
            let task_id = selected[0].as_str().expect("task id");
            assert_eq!(
                ledger
                    .task(task_id)
                    .expect("task")
                    .expect("present")
                    .project_id,
                project,
                "one project's decision never lands in another"
            );
        }
    }

    #[test]
    fn a_dimension_rehydrates_from_its_newest_durable_event() {
        let ledger = ledger();
        TaskScheduler::new(&ledger)
            .start("project-a", "task-1", "goal")
            .expect("start");
        for event_type in ["preview.candidate", "preview.promoted"] {
            ledger
                .record_event("project-a", event_type, None, serde_json::json!({}))
                .expect("event");
        }
        let dimensions = latest_dimensions(&ledger).expect("dimensions");
        let DimensionRecord::LastDurableEvent {
            sequence,
            event_type,
            ..
        } = &dimensions.previews
        else {
            panic!(
                "expected a durable preview record, got {:?}",
                dimensions.previews
            );
        };
        assert_eq!(event_type, "preview.promoted");
        assert!(*sequence > 0);
        assert_eq!(dimensions.terminals, DimensionRecord::NoDurableRecord);
        assert_eq!(dimensions.devices, DimensionRecord::NoDurableRecord);
        assert_eq!(
            dimensions.summary()["previews"]["eventType"],
            "preview.promoted"
        );
    }

    #[test]
    fn event_families_match_whole_segments_only() {
        assert!(StartupDimension::Terminals.matches("terminal.started"));
        assert!(StartupDimension::Terminals.matches("process.terminal_exited"));
        assert!(!StartupDimension::Terminals.matches("terminalization"));
        assert!(StartupDimension::Devices.matches("emulator.booted"));
        assert!(StartupDimension::Devices.matches("android.device.lost"));
        assert!(StartupDimension::Previews.matches("preview.promoted"));
        assert!(!StartupDimension::Previews.matches("previewer"));
    }
}
