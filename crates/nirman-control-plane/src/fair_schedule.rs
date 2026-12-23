//! Weighted fair-share scheduling, priority aging, and cross-project resource
//! accounting (TA §7.2; milestone M34).
//!
//! The scheduler combines fair-share eligibility, project priority, dependency
//! readiness, resource availability, validation urgency, historical profile
//! evidence, and starvation age into one deterministic decision. This module
//! owns the fair-share and aging half: a project's share grows with its weight
//! and with how long its oldest queued task has waited, and shrinks with the
//! virtual runtime it has already consumed. No wall-clock ordering, hash-map
//! iteration order, or worker-arrival order can change the ranking: ties break
//! on virtual runtime and then on the project id.
//!
//! Measurements here are advisory routing data, never authority. The scheduler
//! selects work; it launches nothing and completes nothing.

use crate::ledger::{Ledger, LedgerError, ProjectTaskCounts};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Fair-share configuration (TA §7.2 defaults are conservative and
/// configurable).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FairShareConfig {
    /// Seconds of waiting that add one unit of effective priority.
    pub aging_seconds: u64,
    /// Waiting seconds at which a project counts as starving.
    pub starvation_threshold_seconds: u64,
    /// Weight of a project with no explicit configuration.
    pub default_weight: u32,
}

impl Default for FairShareConfig {
    fn default() -> Self {
        Self {
            aging_seconds: 60,
            starvation_threshold_seconds: 300,
            default_weight: 1,
        }
    }
}

/// One project's fair-share input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectShareState {
    /// Project.
    pub project_id: String,
    /// Configured weight; a larger weight earns a larger share.
    pub weight: u32,
    /// Queued tasks.
    pub queued_tasks: u64,
    /// Running tasks.
    pub running_tasks: u64,
    /// Paused tasks.
    pub paused_tasks: u64,
    /// Live worker leases.
    pub live_workers: u64,
    /// How long the oldest queued task has waited, in seconds.
    pub waiting_seconds: u64,
    /// Service this project has already received (weighted virtual time).
    pub virtual_runtime: u64,
}

/// The persisted fair-share state of one project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSchedulingState {
    /// Project.
    pub project_id: String,
    /// Configured weight.
    pub weight: u32,
    /// Weighted virtual time already served.
    pub virtual_runtime: u64,
    /// Last time the project was selected, epoch seconds.
    pub last_selected_at: Option<u64>,
    /// Last update, epoch seconds.
    pub updated_at: u64,
}

impl FairShareConfig {
    /// Units of age credit for a wait in seconds.
    pub fn age_credit(&self, waiting_seconds: u64) -> u64 {
        if self.aging_seconds == 0 {
            return 0;
        }
        waiting_seconds / self.aging_seconds
    }

    /// The deterministic desirability score; higher is more deserving.
    ///
    /// `weight × (1 + age credit) × 1 000 000 / (virtual runtime + 1)`. Integer
    /// arithmetic only, so the same inputs always give the same score.
    pub fn score(&self, state: &ProjectShareState) -> u128 {
        let weight = u128::from(state.weight.max(1));
        let aging = 1 + u128::from(self.age_credit(state.waiting_seconds));
        weight * aging * 1_000_000 / (u128::from(state.virtual_runtime) + 1)
    }

    /// Rank project ids, most deserving first.
    pub fn rank(&self, states: &[ProjectShareState]) -> Vec<String> {
        let mut ranked: Vec<&ProjectShareState> = states.iter().collect();
        ranked.sort_by(|left, right| {
            self.score(right)
                .cmp(&self.score(left))
                .then_with(|| left.virtual_runtime.cmp(&right.virtual_runtime))
                .then_with(|| left.project_id.cmp(&right.project_id))
        });
        ranked
            .into_iter()
            .map(|state| state.project_id.clone())
            .collect()
    }

    /// The most deserving project, if any.
    pub fn select(&self, states: &[ProjectShareState]) -> Option<String> {
        self.rank(states).into_iter().next()
    }

    /// Projects whose oldest queued task has waited past the starvation
    /// threshold, in deterministic order.
    pub fn starving(&self, states: &[ProjectShareState]) -> Vec<String> {
        let mut starving: Vec<String> = states
            .iter()
            .filter(|state| {
                state.queued_tasks > 0 && state.waiting_seconds >= self.starvation_threshold_seconds
            })
            .map(|state| state.project_id.clone())
            .collect();
        starving.sort();
        starving
    }
}

/// The fair-share scheduler over the durable ledger.
pub struct FairShareScheduler<'a> {
    ledger: &'a Ledger,
    config: FairShareConfig,
}

impl<'a> FairShareScheduler<'a> {
    /// Create a scheduler over `ledger`.
    pub fn new(ledger: &'a Ledger, config: FairShareConfig) -> Self {
        Self { ledger, config }
    }

    /// The configuration in force.
    pub fn config(&self) -> FairShareConfig {
        self.config
    }

    /// Every project's fair-share input at `now`.
    pub fn project_states(&self, now: u64) -> Result<Vec<ProjectShareState>, LedgerError> {
        let counts = self.ledger.project_task_counts()?;
        let workers: BTreeMap<String, u64> = self
            .ledger
            .live_worker_leases_by_project()?
            .into_iter()
            .collect();
        let mut states = Vec::with_capacity(counts.len());
        for ProjectTaskCounts {
            project_id,
            queued,
            running,
            paused,
            oldest_queued_at,
        } in counts
        {
            let stored = self
                .ledger
                .project_scheduling_state(&project_id)?
                .unwrap_or_else(|| ProjectSchedulingState {
                    project_id: project_id.clone(),
                    weight: self.config.default_weight,
                    virtual_runtime: 0,
                    last_selected_at: None,
                    updated_at: now,
                });
            states.push(ProjectShareState {
                project_id: project_id.clone(),
                weight: stored.weight,
                queued_tasks: queued,
                running_tasks: running,
                paused_tasks: paused,
                live_workers: workers.get(&project_id).copied().unwrap_or(0),
                waiting_seconds: oldest_queued_at
                    .map(|oldest| now.saturating_sub(oldest))
                    .unwrap_or(0),
                virtual_runtime: stored.virtual_runtime,
            });
        }
        Ok(states)
    }

    /// Rank projects at `now`.
    pub fn rank(&self, now: u64) -> Result<Vec<String>, LedgerError> {
        Ok(self.config.rank(&self.project_states(now)?))
    }

    /// The project that should receive the next dispatch, if any.
    pub fn select(&self, now: u64) -> Result<Option<String>, LedgerError> {
        Ok(self.config.select(&self.project_states(now)?))
    }

    /// Starving projects at `now`.
    pub fn starving(&self, now: u64) -> Result<Vec<String>, LedgerError> {
        Ok(self.config.starving(&self.project_states(now)?))
    }

    /// Charge `cost` units of service to a project and return its new virtual
    /// runtime. Weighted fair queueing charges `cost / weight`.
    pub fn charge(&self, project_id: &str, cost: u64, now: u64) -> Result<u64, LedgerError> {
        let weight = self
            .ledger
            .project_scheduling_state(project_id)?
            .map(|state| state.weight)
            .unwrap_or(self.config.default_weight)
            .max(1);
        let charge = cost.div_ceil(u64::from(weight));
        let runtime = self
            .ledger
            .charge_project_virtual_runtime(project_id, charge, now)?;
        self.ledger.mark_project_selected(project_id, now)?;
        Ok(runtime)
    }

    /// Set a project's weight.
    pub fn set_weight(&self, project_id: &str, weight: u32, now: u64) -> Result<(), LedgerError> {
        if weight == 0 {
            return Err(LedgerError::UnknownGraphToken {
                field: "weight".to_owned(),
                token: "0".to_owned(),
            });
        }
        self.ledger.set_project_weight(project_id, weight, now)
    }
}

/// Persistence of the per-project fair-share state (TA §7.2).
impl Ledger {
    /// Read one project's scheduling state.
    pub fn project_scheduling_state(
        &self,
        project_id: &str,
    ) -> Result<Option<ProjectSchedulingState>, LedgerError> {
        let connection = self.lock_connection();
        let record = connection
            .query_row(
                "SELECT project_id, weight, virtual_runtime, last_selected_at, updated_at
                 FROM project_scheduling_state WHERE project_id = ?1",
                rusqlite::params![project_id],
                |row| {
                    Ok(ProjectSchedulingState {
                        project_id: row.get(0)?,
                        weight: row.get::<_, i64>(1)? as u32,
                        virtual_runtime: row.get::<_, i64>(2)? as u64,
                        last_selected_at: row.get::<_, Option<i64>>(3)?.map(|value| value as u64),
                        updated_at: row.get::<_, i64>(4)? as u64,
                    })
                },
            )
            .optional()?;
        Ok(record)
    }

    /// Add `amount` to a project's virtual runtime, creating the row when it
    /// does not exist yet.
    pub fn charge_project_virtual_runtime(
        &self,
        project_id: &str,
        amount: u64,
        now: u64,
    ) -> Result<u64, LedgerError> {
        let connection = self.lock_connection();
        connection.execute(
            "INSERT INTO project_scheduling_state
                (project_id, weight, virtual_runtime, last_selected_at, updated_at)
             VALUES (?1, 1, ?2, NULL, ?3)
             ON CONFLICT(project_id) DO UPDATE SET
               virtual_runtime = virtual_runtime + excluded.virtual_runtime,
               updated_at = excluded.updated_at",
            rusqlite::params![project_id, amount as i64, now as i64],
        )?;
        let runtime: i64 = connection.query_row(
            "SELECT virtual_runtime FROM project_scheduling_state WHERE project_id = ?1",
            rusqlite::params![project_id],
            |row| row.get(0),
        )?;
        Ok(runtime as u64)
    }

    /// Record that a project was selected at `now`.
    pub fn mark_project_selected(&self, project_id: &str, now: u64) -> Result<(), LedgerError> {
        let connection = self.lock_connection();
        connection.execute(
            "INSERT INTO project_scheduling_state
                (project_id, weight, virtual_runtime, last_selected_at, updated_at)
             VALUES (?1, 1, 0, ?2, ?2)
             ON CONFLICT(project_id) DO UPDATE SET
               last_selected_at = excluded.last_selected_at,
               updated_at = excluded.updated_at",
            rusqlite::params![project_id, now as i64],
        )?;
        Ok(())
    }

    /// Set a project's weight, preserving its virtual runtime.
    pub fn set_project_weight(
        &self,
        project_id: &str,
        weight: u32,
        now: u64,
    ) -> Result<(), LedgerError> {
        let connection = self.lock_connection();
        connection.execute(
            "INSERT INTO project_scheduling_state
                (project_id, weight, virtual_runtime, last_selected_at, updated_at)
             VALUES (?1, ?2, 0, NULL, ?3)
             ON CONFLICT(project_id) DO UPDATE SET
               weight = excluded.weight,
               updated_at = excluded.updated_at",
            rusqlite::params![project_id, weight, now as i64],
        )?;
        Ok(())
    }
}

use rusqlite::OptionalExtension;

#[cfg(test)]
mod tests {
    use super::*;

    fn state(id: &str, weight: u32, waiting: u64, runtime: u64) -> ProjectShareState {
        ProjectShareState {
            project_id: id.to_owned(),
            weight,
            queued_tasks: 1,
            running_tasks: 0,
            paused_tasks: 0,
            live_workers: 0,
            waiting_seconds: waiting,
            virtual_runtime: runtime,
        }
    }

    #[test]
    fn larger_weight_and_longer_wait_outrank_nothing_else_changing() {
        let config = FairShareConfig::default();
        let states = [
            state("light", 1, 0, 0),
            state("heavy", 4, 0, 0),
            state("waited", 1, 120, 0),
        ];
        let ranked = config.rank(&states);
        assert_eq!(ranked[0], "heavy");
        assert_eq!(ranked[1], "waited");
        assert_eq!(ranked[2], "light");
    }

    #[test]
    fn virtual_runtime_decays_a_project_that_already_ran() {
        let config = FairShareConfig::default();
        let states = [state("served", 1, 0, 100), state("fresh", 1, 0, 0)];
        assert_eq!(config.select(&states).as_deref(), Some("fresh"));
    }

    #[test]
    fn ranking_is_total_and_independent_of_input_order() {
        let config = FairShareConfig::default();
        let states = [state("b", 1, 0, 0), state("a", 1, 0, 0)];
        assert_eq!(config.rank(&states), ["a", "b"]);
        let mut reversed = states.to_vec();
        reversed.reverse();
        assert_eq!(config.rank(&reversed), ["a", "b"]);
    }

    #[test]
    fn starvation_is_detected_from_wait_age_not_worker_liveness() {
        let config = FairShareConfig::default();
        let states = [state("starving", 1, 300, 0), state("busy", 1, 299, 0)];
        assert_eq!(config.starving(&states), ["starving"]);
    }

    #[test]
    fn ledger_state_charges_weighted_runtime_and_keeps_weights() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p", "t1", "goal").expect("task");
        let scheduler = FairShareScheduler::new(&ledger, FairShareConfig::default());
        scheduler.set_weight("p", 4, 10).expect("weight");
        assert_eq!(scheduler.charge("p", 8, 11).expect("charge"), 2);
        assert_eq!(scheduler.charge("p", 1, 12).expect("charge"), 3);
        let stored = ledger
            .project_scheduling_state("p")
            .expect("state")
            .expect("row");
        assert_eq!(stored.weight, 4);
        assert_eq!(stored.virtual_runtime, 3);
        assert_eq!(stored.last_selected_at, Some(12));
    }

    #[test]
    fn cross_project_accounting_counts_tasks_and_live_workers_per_project() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        ledger.create_task("p1", "a", "goal").expect("task");
        ledger.create_task("p2", "b", "goal").expect("task");
        ledger.create_task("p2", "c", "goal").expect("task");
        let counts = ledger.project_task_counts().expect("counts");
        let p2 = counts
            .iter()
            .find(|counts| counts.project_id == "p2")
            .expect("p2");
        assert_eq!(p2.queued, 2);
        assert!(p2.oldest_queued_at.is_some());
        assert_eq!(
            ledger.projects_with_tasks().expect("projects"),
            ["p1", "p2"]
        );
    }
}
