//! The durable runtime execution loop (TA §7.1; milestone M25).
//!
//! A runtime tick is deterministic and idempotent. It consumes one immutable
//! input snapshot, reclaims leases and claims whose liveness is gone, selects
//! ready work across projects through the fair-share scheduler, and persists
//! the decision under the snapshot's identity. Running the same tick twice
//! returns the stored decision and launches nothing twice: a task that is
//! already admitted, claimed, or leased is never selected again, and a retry
//! needs a new attempt or lease identity (TA §7.1).
//!
//! The tick selects; it does not launch. A worker launch intent binds a role,
//! workspace, model profile, pipe, and executable that only the dispatch use
//! case can resolve, so the tick reports the selection and the next action and
//! leaves launch to that path.

use crate::capacity::{LaunchReservation, LaunchReservationRequest, WorkerLaunchCapacity};
use crate::coordination::TaskClaim;
use crate::fair_schedule::{FairShareConfig, FairShareScheduler};
use crate::ledger::{
    Ledger, LedgerError, TaskRecord, append_event, json_decode_error, json_encode_error,
    next_sequence,
};
use crate::worker_lease::WorkerLeaseReclaim;
use serde::{Deserialize, Serialize};

/// One immutable runtime-tick input snapshot (TA §7.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeTickInput {
    /// Identity of this input snapshot; the tick's idempotency key.
    pub tick_key: String,
    /// Restrict the tick to one project, or span every project with tasks.
    pub project_id: Option<String>,
    /// Input event-sequence watermark the snapshot was taken at.
    pub event_watermark: u64,
    /// Scheduler configuration version.
    pub scheduler_config_version: u64,
    /// Most tasks this tick may select.
    pub max_launches: usize,
    /// Claims older than this are stale, epoch seconds.
    pub stale_claim_before: u64,
    /// Tick time, epoch seconds.
    pub now: u64,
}

/// One runtime-tick decision (TA §7.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeTickDecision {
    /// The input snapshot this decision answers.
    pub tick_key: String,
    /// Tasks selected for dispatch, in fair-share order.
    pub selected_tasks: Vec<String>,
    /// Ready tasks the launch bound deferred.
    pub deferred_tasks: Vec<String>,
    /// Worker leases reclaimed by liveness inspection.
    pub reclaimed_leases: Vec<String>,
    /// Task claims reclaimed as stale.
    pub reclaimed_claims: Vec<TaskClaim>,
    /// Deterministic reason codes.
    pub reason_codes: Vec<String>,
    /// What the runtime does next.
    pub next_action: String,
    /// When the runtime should next wake.
    pub next_wake_condition: String,
    /// The durable capacity reservations this tick committed, one per
    /// selected task (TA §27.3). A task appears in
    /// [`Self::selected_tasks`] only when it has a reservation here.
    #[serde(default)]
    pub reservations: Vec<LaunchReservation>,
    /// Event sequence of the recorded tick, when one was recorded.
    pub output_event_sequence: Option<u64>,
    /// Whether this call returned a stored decision instead of computing one.
    pub replayed: bool,
}

/// The restart-recovery result: resumed tasks, fenced leases, and reclaimed
/// claims.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeRestartOutcome {
    /// Tasks proposed back into recovery by the recovery authority.
    pub resumed_tasks: Vec<TaskRecord>,
    /// Leases reclaimed after their liveness was lost.
    pub reclaimed_leases: Vec<WorkerLeaseReclaim>,
    /// Claims reclaimed as stale.
    pub reclaimed_claims: Vec<TaskClaim>,
    /// Reservations whose window closed before their launch, and which
    /// therefore stopped holding capacity.
    pub released_reservations: usize,
}

/// The physical envelope a tick selects work within (BS §26.3).
///
/// The envelope is host capacity only: worker slots, the isolated workspace of
/// each launch, and the provider-concurrency slot a launch draws on. It never
/// encodes a token, request, monetary, or elapsed-time budget, because AI usage
/// carries no admission authority (ADR-218).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeCapacityPolicy {
    /// The active-worker envelope the tick reserves within.
    pub capacity: WorkerLaunchCapacity,
    /// The namespace a launch workspace is named in. Each launch gets its own
    /// workspace under it, because a write-capable worker owns its workspace
    /// exclusively (BS §26.4).
    pub workspace_namespace: String,
    /// The provider-concurrency slot a launch will draw on, when the work calls
    /// a provider. The slot is reserved before the task is selected.
    pub provider_slot: Option<String>,
    /// How long a reservation holds its capacity if the launch never happens.
    pub reservation_ttl_seconds: u64,
}

impl Default for RuntimeCapacityPolicy {
    fn default() -> Self {
        Self {
            capacity: WorkerLaunchCapacity::default(),
            workspace_namespace: "workspace".to_owned(),
            provider_slot: None,
            reservation_ttl_seconds: 300,
        }
    }
}

impl RuntimeCapacityPolicy {
    /// The isolated workspace a launch for `task_id` of `project_id` will use.
    pub fn workspace_for(&self, project_id: &str, task_id: &str) -> String {
        format!(
            "{}/{project_id}/{task_id}",
            self.workspace_namespace.trim_end_matches('/')
        )
    }
}

/// The runtime loop over the durable ledger.
pub struct RuntimeLoop<'a> {
    ledger: &'a Ledger,
    fair: FairShareScheduler<'a>,
    capacity: RuntimeCapacityPolicy,
}

impl<'a> RuntimeLoop<'a> {
    /// Create the runtime loop over `ledger`.
    pub fn new(ledger: &'a Ledger, fair_config: FairShareConfig) -> Self {
        Self {
            ledger,
            fair: FairShareScheduler::new(ledger, fair_config),
            capacity: RuntimeCapacityPolicy::default(),
        }
    }

    /// Select work within `capacity` instead of the documented defaults.
    #[must_use]
    pub fn with_capacity(mut self, capacity: RuntimeCapacityPolicy) -> Self {
        self.capacity = capacity;
        self
    }

    /// Run one idempotent tick.
    ///
    /// A repeated [`RuntimeTickInput::tick_key`] returns the stored decision
    /// with `replayed = true` and performs no second reclaim, selection, or
    /// charge.
    pub fn tick(&self, input: &RuntimeTickInput) -> Result<RuntimeTickDecision, LedgerError> {
        if input.tick_key.is_empty() {
            return Err(LedgerError::InvalidRuntimeTick(
                "the tick has no identity".into(),
            ));
        }
        if let Some(decision) = self.ledger.runtime_tick(&input.tick_key)? {
            let mut decision = decision;
            decision.replayed = true;
            return Ok(decision);
        }

        let reclaimed_leases = self
            .ledger
            .reclaim_expired_worker_leases(input.now)?
            .into_iter()
            .map(|reclaim| reclaim.lease.lease_id)
            .collect::<Vec<_>>();
        let reclaimed_claims = self.ledger.reclaim_stale_claims(input.stale_claim_before)?;

        let ranked_projects = match &input.project_id {
            Some(project_id) => vec![project_id.clone()],
            None => self.fair.rank(input.now)?,
        };
        let mut selected_tasks = Vec::new();
        let mut reservations: Vec<LaunchReservation> = Vec::new();
        let mut deferred_tasks = Vec::new();
        let mut selected_project: Option<String> = None;
        let mut capacity_deferrals: Vec<&'static str> = Vec::new();
        // One round-robin turn per project per round, so no project drains the
        // whole launch bound while another waits.
        let mut queues: Vec<(String, Vec<String>)> = Vec::new();
        for project_id in ranked_projects {
            let mut ready = Vec::new();
            for task_id in self.ledger.ready_tasks(&project_id)? {
                if self.ledger.task_has_live_worker_lease(&task_id)? {
                    deferred_tasks.push(task_id);
                } else {
                    ready.push(task_id);
                }
            }
            queues.push((project_id, ready));
        }
        let mut round = 0;
        loop {
            let mut any = false;
            for (project_id, queue) in &queues {
                if let Some(task_id) = queue.get(round) {
                    any = true;
                    if selected_tasks.len() >= input.max_launches {
                        deferred_tasks.push(task_id.clone());
                        continue;
                    }
                    // BS section 26.3 and TA section 27.3: the workspace, worker
                    // slot, and provider slot a launch needs are reserved
                    // durably before the task is selected. A candidate whose
                    // capacity cannot be reserved is not selected at all: it is
                    // deferred, and the tick never reports work it has not
                    // reserved.
                    let request = LaunchReservationRequest {
                        tick_key: input.tick_key.clone(),
                        project_id: project_id.clone(),
                        task_id: task_id.clone(),
                        workspace: self.capacity.workspace_for(project_id, task_id),
                        provider_slot: self.capacity.provider_slot.clone(),
                        ttl_seconds: self.capacity.reservation_ttl_seconds,
                    };
                    match self.ledger.reserve_launch_capacity(
                        &request,
                        input.now,
                        &self.capacity.capacity,
                    ) {
                        Ok(reservation) => {
                            selected_tasks.push(task_id.clone());
                            reservations.push(reservation);
                            selected_project.get_or_insert_with(|| project_id.clone());
                        }
                        Err(LedgerError::CapacityExhausted { scope, .. }) => {
                            deferred_tasks.push(task_id.clone());
                            if !capacity_deferrals.contains(&scope) {
                                capacity_deferrals.push(scope);
                            }
                        }
                        Err(_) => {
                            // The task left the ready set between the read and
                            // the reservation. It is deferred, never selected.
                            deferred_tasks.push(task_id.clone());
                            if !capacity_deferrals.contains(&"unavailable") {
                                capacity_deferrals.push("unavailable");
                            }
                        }
                    }
                }
            }
            if !any {
                break;
            }
            round += 1;
        }

        let mut reason_codes = Vec::new();
        if !reclaimed_leases.is_empty() {
            reason_codes.push("LEASE_EXPIRED_RECLAIMED".to_owned());
        }
        if !reclaimed_claims.is_empty() {
            reason_codes.push("STALE_CLAIM_RECLAIMED".to_owned());
        }
        for scope in &capacity_deferrals {
            reason_codes.push(
                match *scope {
                    "task" => "TASK_CAPACITY_EXHAUSTED",
                    "workspace" => "WORKSPACE_BUSY",
                    "provider" => "PROVIDER_CAPACITY_EXHAUSTED",
                    "global" => "WORKER_CAPACITY_EXHAUSTED",
                    _ => "RESERVATION_UNAVAILABLE",
                }
                .to_owned(),
            );
        }
        if selected_tasks.is_empty() {
            reason_codes.push(if capacity_deferrals.is_empty() {
                "NO_READY_TASK".to_owned()
            } else {
                "CAPACITY_DEFERRED".to_owned()
            });
        } else {
            reason_codes.push("FAIR_SHARE_SELECTED".to_owned());
        }
        if !deferred_tasks.is_empty() {
            reason_codes.push("LAUNCH_BOUND_DEFERRED".to_owned());
        }

        let reservation_ids: Vec<String> = reservations
            .iter()
            .map(|reservation| reservation.reservation_id.clone())
            .collect();
        let mut decision = RuntimeTickDecision {
            tick_key: input.tick_key.clone(),
            selected_tasks: selected_tasks.clone(),
            deferred_tasks,
            reclaimed_leases,
            reclaimed_claims,
            reason_codes,
            next_action: if selected_tasks.is_empty() {
                "WAIT_FOR_READY_TASK".to_owned()
            } else {
                "DISPATCH_SELECTED_TASKS".to_owned()
            },
            next_wake_condition: "READY_TASK_OR_LEASE_EXPIRY".to_owned(),
            reservations,
            output_event_sequence: None,
            replayed: false,
        };

        let (inserted, event_sequence) = self.ledger.record_runtime_tick(
            &input.tick_key,
            input.project_id.as_deref(),
            input.event_watermark,
            &decision,
            selected_project.as_deref(),
            serde_json::json!({
                "tickKey": input.tick_key,
                "eventWatermark": input.event_watermark,
                "schedulerConfigVersion": input.scheduler_config_version,
                "selectedTasks": selected_tasks,
                "reservations": reservation_ids,
                "nextAction": decision.next_action,
            }),
            input.now,
        )?;
        if !inserted {
            // Another caller committed the same snapshot first.
            let mut stored = self
                .ledger
                .runtime_tick(&input.tick_key)?
                .ok_or_else(|| LedgerError::RuntimeTickConflict(input.tick_key.clone()))?;
            stored.replayed = true;
            return Ok(stored);
        }
        decision.output_event_sequence = event_sequence;

        // Charge service only after the decision is durable: a replay returns
        // the stored decision and never charges again.
        for task_id in &decision.selected_tasks {
            if let Some(task) = self.ledger.task(task_id)? {
                self.fair.charge(&task.project_id, 1, input.now)?;
            }
        }
        Ok(decision)
    }

    /// Recover after a supervisor restart.
    ///
    /// Interrupted tasks are proposed back into recovery by the recovery
    /// authority, expired worker leases are fenced with a higher epoch, and
    /// stale claims are released. The next tick then resumes from durable
    /// state; nothing is resumed from memory.
    pub fn resume_after_restart(
        &self,
        now: u64,
        stale_claim_before: u64,
    ) -> Result<RuntimeRestartOutcome, LedgerError> {
        let resumed_tasks = self.ledger.recover_interrupted()?;
        let reclaimed_leases = self.ledger.reclaim_expired_worker_leases(now)?;
        let reclaimed_claims = self.ledger.reclaim_stale_claims(stale_claim_before)?;
        // A reservation made by a tick that never reached its launch stops
        // holding capacity once its window closes, so a restart cannot strand
        // the host's worker slots on work nobody launched.
        let released_reservations = self.ledger.release_expired_launch_reservations(now)?;
        Ok(RuntimeRestartOutcome {
            resumed_tasks,
            reclaimed_leases,
            reclaimed_claims,
            released_reservations,
        })
    }
}

/// Persistence of runtime-tick decisions (TA §7.1).
impl Ledger {
    /// Read the stored decision for a tick identity.
    pub fn runtime_tick(&self, tick_key: &str) -> Result<Option<RuntimeTickDecision>, LedgerError> {
        let connection = self.lock_connection();
        let body: Option<String> = connection
            .query_row(
                "SELECT decision FROM runtime_ticks WHERE tick_key = ?1",
                rusqlite::params![tick_key],
                |row| row.get(0),
            )
            .optional()?;
        body.map(|body| serde_json::from_str(&body).map_err(json_decode_error))
            .transpose()
    }

    /// Persist a tick decision and its event atomically.
    ///
    /// Returns `(inserted, event_sequence)`. When the identity is already
    /// taken, nothing is written and `(false, None)` is returned. The stored
    /// decision carries the event sequence, so a replay returns exactly what
    /// the first call produced.
    #[allow(clippy::too_many_arguments)]
    pub fn record_runtime_tick(
        &self,
        tick_key: &str,
        project_id: Option<&str>,
        event_watermark: u64,
        decision: &RuntimeTickDecision,
        event_project: Option<&str>,
        event_payload: serde_json::Value,
        now: u64,
    ) -> Result<(bool, Option<u64>), LedgerError> {
        let mut connection = self.lock_connection();
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let exists: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM runtime_ticks WHERE tick_key = ?1",
            rusqlite::params![tick_key],
            |row| row.get(0),
        )?;
        if exists > 0 {
            return Ok((false, None));
        }
        let mut stored = decision.clone();
        stored.replayed = false;
        let event_sequence = match event_project {
            Some(project) => {
                let sequence = next_sequence(&transaction, project)?;
                append_event(
                    &transaction,
                    project,
                    sequence,
                    "runtime.tick",
                    None,
                    &event_payload,
                    now,
                )?;
                stored.output_event_sequence = Some(sequence);
                Some(sequence)
            }
            None => None,
        };
        let body = serde_json::to_string(&stored).map_err(json_encode_error)?;
        transaction.execute(
            "INSERT INTO runtime_ticks
                (tick_key, project_id, input_watermark, decision, next_action, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                tick_key,
                project_id,
                event_watermark as i64,
                body,
                stored.next_action,
                now as i64
            ],
        )?;
        transaction.commit()?;
        Ok((true, event_sequence))
    }
}

use rusqlite::OptionalExtension;

#[cfg(test)]
mod tests {
    use super::*;

    fn input(key: &str, now: u64) -> RuntimeTickInput {
        RuntimeTickInput {
            tick_key: key.to_owned(),
            project_id: None,
            event_watermark: 1,
            scheduler_config_version: 1,
            max_launches: 2,
            stale_claim_before: now,
            now,
        }
    }

    #[test]
    fn a_tick_selects_ready_work_across_projects_in_fair_order() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        for (project, task) in [("p1", "t1"), ("p1", "t2"), ("p2", "t3")] {
            ledger.create_task(project, task, "goal").expect("task");
        }
        let runtime = RuntimeLoop::new(&ledger, FairShareConfig::default());
        let decision = runtime.tick(&input("tick-1", 100)).expect("tick");
        assert_eq!(decision.selected_tasks.len(), 2);
        assert_eq!(decision.deferred_tasks.len(), 1);
        assert_eq!(decision.next_action, "DISPATCH_SELECTED_TASKS");
        assert!(!decision.replayed);
        assert!(decision.output_event_sequence.is_some());
        // Both projects were considered: the first selected task from each
        // project appears before the deferred one.
        assert_eq!(decision.selected_tasks[0], "t1");
        assert_eq!(decision.selected_tasks[1], "t3");
        assert_eq!(decision.deferred_tasks, ["t2"]);
    }

    #[test]
    fn replaying_a_tick_key_returns_the_stored_decision_without_side_effects() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        let runtime = RuntimeLoop::new(&ledger, FairShareConfig::default());
        let first = runtime.tick(&input("tick-1", 100)).expect("first");
        let events = ledger.events_after("p", 0).expect("events").len();
        let runtime_state = ledger
            .project_scheduling_state("p")
            .expect("state")
            .expect("row");

        let second = runtime.tick(&input("tick-1", 100)).expect("replay");
        assert!(second.replayed);
        assert_eq!(second.selected_tasks, first.selected_tasks);
        assert_eq!(second.output_event_sequence, first.output_event_sequence);
        assert_eq!(ledger.events_after("p", 0).expect("events").len(), events);
        assert_eq!(
            ledger
                .project_scheduling_state("p")
                .expect("state")
                .expect("row"),
            runtime_state,
            "a replay does not charge fair-share runtime again"
        );
    }

    #[test]
    fn a_claimed_or_leased_task_is_never_selected_twice() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t", "goal").expect("task");
        assert!(ledger.claim_task("t", "worker-a").expect("claim").is_some());
        let runtime = RuntimeLoop::new(&ledger, FairShareConfig::default());
        let decision = runtime.tick(&input("tick-1", 100)).expect("tick");
        assert!(decision.selected_tasks.is_empty());
        assert_eq!(decision.reason_codes, ["NO_READY_TASK"]);
        assert_eq!(decision.next_action, "WAIT_FOR_READY_TASK");
    }

    #[test]
    fn a_tick_without_identity_is_rejected() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        let runtime = RuntimeLoop::new(&ledger, FairShareConfig::default());
        let error = runtime.tick(&input("", 100)).expect_err("no identity");
        assert!(matches!(error, LedgerError::InvalidRuntimeTick(_)));
    }

    #[test]
    fn restart_recovery_requeues_interrupted_work_from_durable_state() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        crate::scheduler::TaskScheduler::new(&ledger)
            .start("p", "t", "goal")
            .expect("running task");
        let runtime = RuntimeLoop::new(&ledger, FairShareConfig::default());
        let outcome = runtime.resume_after_restart(100, 100).expect("restart");
        assert_eq!(outcome.resumed_tasks.len(), 1);
        let state = ledger.task("t").expect("task").expect("row").state;
        assert_eq!(
            state,
            nirman_domain::lifecycle::TaskExecutionState::Recovering
        );
    }
}
