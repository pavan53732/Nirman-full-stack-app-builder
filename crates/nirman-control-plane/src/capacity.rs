//! Launch-capacity reservations and the active-worker capacity envelope
//! (build spec §26.3, §26.4; technical architecture §27.3).
//!
//! A runtime tick may not report a task as selected for launch until the
//! physical capacity that launch needs is durably reserved: a worker slot, the
//! task's own isolated workspace, and — when the work will call a provider — a
//! provider-concurrency slot. The reservation is written before the decision
//! that names it, so a supervisor that stops between the decision and the spawn
//! neither loses its capacity claim nor permits a second tick to over-commit
//! the host.
//!
//! Reservations are capacity records only. They grant no permission, change no
//! task-execution state, and never select work by themselves: the tick decides,
//! and `LifecycleAuthority` remains the only committer of lifecycle state.

use crate::ledger::{Ledger, LedgerError, append_event, next_sequence};
use nirman_domain::lifecycle::TaskExecutionState;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

/// The physical worker-capacity envelope of one control plane (BS §26.3).
///
/// These are host and runtime limits only. No field here may ever be derived
/// from token, request, monetary, reasoning, or elapsed-goal usage: AI usage is
/// telemetry and carries no admission authority (ADR-218).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerLaunchCapacity {
    /// Total active workers, the §26.3 "minimum of 8 or available-resource
    /// policy" bound.
    pub max_active_workers: usize,
    /// Concurrent workers for one task. The ledger admits one live lease per
    /// task, so the default is one; a deployment may tighten it further but a
    /// value above the §26.3 write-capable ceiling of three is never used.
    pub max_workers_per_task: usize,
    /// Concurrent workers against one provider profile: the §26.3
    /// provider-concurrency reservation.
    pub provider_concurrency: usize,
}

impl Default for WorkerLaunchCapacity {
    fn default() -> Self {
        Self {
            max_active_workers: 8,
            max_workers_per_task: 1,
            provider_concurrency: 8,
        }
    }
}

impl WorkerLaunchCapacity {
    /// The §26.3 write-capable ceiling per task.
    pub const MAX_WRITE_WORKERS_PER_TASK: usize = 3;

    /// The per-task bound actually in force: never above the documented
    /// ceiling.
    #[must_use]
    pub fn effective_workers_per_task(&self) -> usize {
        self.max_workers_per_task
            .clamp(1, Self::MAX_WRITE_WORKERS_PER_TASK)
    }
}

/// A durable reservation of the capacity one launch needs (TA §27.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchReservation {
    /// Reservation identity; derived from the tick and task, so a replay of the
    /// same tick names the same reservation.
    pub reservation_id: String,
    /// The runtime tick that committed the reservation.
    pub tick_key: String,
    /// Owning project.
    pub project_id: String,
    /// The task the reservation is held for.
    pub task_id: String,
    /// The isolated workspace the worker will run in (BS §26.4).
    pub workspace: String,
    /// The provider-concurrency slot the launch draws on, when it draws one.
    pub provider_slot: Option<String>,
    /// Reservation time, epoch seconds.
    pub reserved_at: u64,
    /// Expiry, epoch seconds: a reservation that outlives the launch it was
    /// made for stops holding capacity.
    pub expires_at: u64,
    /// Release time, epoch seconds; absent while the reservation is live.
    pub released_at: Option<u64>,
}

impl LaunchReservation {
    /// Whether the reservation still holds capacity at `now`.
    #[must_use]
    pub fn is_live_at(&self, now: u64) -> bool {
        self.released_at.is_none() && self.expires_at > now
    }
}

/// What a caller asks the ledger to reserve before selecting a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchReservationRequest {
    /// The runtime tick asking for the reservation.
    pub tick_key: String,
    /// Owning project.
    pub project_id: String,
    /// The candidate task.
    pub task_id: String,
    /// The isolated workspace the worker will run in.
    pub workspace: String,
    /// The provider-concurrency slot the launch will draw on.
    pub provider_slot: Option<String>,
    /// How long the reservation holds capacity if the launch never happens.
    pub ttl_seconds: u64,
}

const RESERVATION_COLUMNS: &str = concat!(
    "reservation_id, tick_key, project_id, task_id, workspace, provider_slot, ",
    "reserved_at, expires_at, released_at"
);

fn row_to_reservation(row: &rusqlite::Row<'_>) -> rusqlite::Result<LaunchReservation> {
    Ok(LaunchReservation {
        reservation_id: row.get(0)?,
        tick_key: row.get(1)?,
        project_id: row.get(2)?,
        task_id: row.get(3)?,
        workspace: row.get(4)?,
        provider_slot: row.get(5)?,
        reserved_at: row.get::<_, i64>(6)? as u64,
        expires_at: row.get::<_, i64>(7)? as u64,
        released_at: row.get::<_, Option<i64>>(8)?.map(|value| value as u64),
    })
}

impl Ledger {
    /// Reserve the capacity one launch needs, or refuse the launch.
    ///
    /// The reservation is one immediate transaction that first releases
    /// reservations whose window closed, then verifies — against durable state,
    /// not against the caller's view of it — that the task is still queued,
    /// unclaimed, and dependency-satisfied, and that the workspace, provider,
    /// per-task, and global capacity are all available. A refusal names the
    /// saturated scope; nothing is written for it.
    ///
    /// Repeating the same request returns the reservation already held for that
    /// tick and task, so a retried tick neither double-books capacity nor
    /// loses it.
    pub fn reserve_launch_capacity(
        &self,
        request: &LaunchReservationRequest,
        now: u64,
        capacity: &WorkerLaunchCapacity,
    ) -> Result<LaunchReservation, LedgerError> {
        for (field, value) in [
            ("tickKey", request.tick_key.trim()),
            ("projectId", request.project_id.trim()),
            ("taskId", request.task_id.trim()),
            ("workspace", request.workspace.trim()),
        ] {
            if value.is_empty() {
                return Err(LedgerError::InvalidRuntimeTick(format!(
                    "a launch reservation needs a non-empty {field}"
                )));
            }
        }
        if request.ttl_seconds == 0 {
            return Err(LedgerError::InvalidRuntimeTick(
                "a launch reservation needs a positive ttlSeconds".to_owned(),
            ));
        }
        let reservation_id = format!(
            "reservation-{}-{}-{}",
            request.project_id, request.task_id, request.tick_key
        );
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // A reservation whose window closed stops holding capacity. This runs
        // inside the same transaction, so the counts below already exclude it.
        transaction.execute(
            "UPDATE launch_reservations SET released_at = ?1
             WHERE released_at IS NULL AND expires_at <= ?1",
            params![now as i64],
        )?;
        let task: Option<(String, String)> = transaction
            .query_row(
                "SELECT project_id, state FROM tasks WHERE task_id = ?1",
                params![request.task_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((project_id, state_token)) = task else {
            return Err(LedgerError::TaskNotFound(request.task_id.clone()));
        };
        if project_id != request.project_id {
            return Err(LedgerError::TaskNotFound(request.task_id.clone()));
        }
        let state = TaskExecutionState::parse(&state_token).ok_or_else(|| {
            LedgerError::MalformedTransition(format!(
                "task {} has unknown state '{state_token}'",
                request.task_id
            ))
        })?;
        if state != TaskExecutionState::Queued {
            return Err(LedgerError::TaskNotRunnableForLaunch {
                task_id: request.task_id.clone(),
                state,
            });
        }
        let claimed: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM task_claims WHERE task_id = ?1",
            params![request.task_id],
            |row| row.get(0),
        )?;
        if claimed > 0 {
            return Err(LedgerError::TaskNotRunnableForLaunch {
                task_id: request.task_id.clone(),
                state,
            });
        }
        let blocked: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM task_dependencies d
             JOIN tasks dependency ON dependency.task_id = d.depends_on_task_id
             WHERE d.task_id = ?1 AND dependency.state <> ?2",
            params![request.task_id, TaskExecutionState::Completed.as_str()],
            |row| row.get(0),
        )?;
        if blocked > 0 {
            return Err(LedgerError::TaskNotRunnableForLaunch {
                task_id: request.task_id.clone(),
                state,
            });
        }
        let existing: Option<LaunchReservation> = transaction
            .query_row(
                &format!(
                    "SELECT {RESERVATION_COLUMNS} FROM launch_reservations
                     WHERE task_id = ?1 AND released_at IS NULL"
                ),
                params![request.task_id],
                row_to_reservation,
            )
            .optional()?;
        if let Some(existing) = existing {
            if existing.reservation_id == reservation_id {
                // The same tick asked twice: the capacity is already reserved.
                return Ok(existing);
            }
            return Err(LedgerError::CapacityExhausted {
                scope: "task",
                limit: capacity.effective_workers_per_task() as u64,
            });
        }
        let workspace_busy: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM launch_reservations
             WHERE workspace = ?1 AND released_at IS NULL",
            params![request.workspace],
            |row| row.get(0),
        )?;
        if workspace_busy > 0 {
            // A write-capable worker owns its workspace exclusively (BS §26.4).
            return Err(LedgerError::CapacityExhausted {
                scope: "workspace",
                limit: 1,
            });
        }
        if let Some(slot) = &request.provider_slot {
            let slot_live: i64 = transaction.query_row(
                "SELECT COUNT(*) FROM launch_reservations
                 WHERE provider_slot = ?1 AND released_at IS NULL",
                params![slot],
                |row| row.get(0),
            )?;
            if slot_live >= capacity.provider_concurrency as i64 {
                return Err(LedgerError::CapacityExhausted {
                    scope: "provider",
                    limit: capacity.provider_concurrency as u64,
                });
            }
        }
        // A task counts once: a reservation and the lease it later becomes are
        // the same capacity claim, so they are unioned rather than summed.
        let active_tasks: i64 = transaction.query_row(
            "SELECT COUNT(*) FROM (
                 SELECT task_id FROM launch_reservations WHERE released_at IS NULL
                 UNION
                 SELECT task_id FROM worker_leases WHERE assignment_status IN (?1, ?2)
             )",
            params![
                crate::worker_lease::WorkerAssignmentStatus::Assigned.as_str(),
                crate::worker_lease::WorkerAssignmentStatus::Active.as_str()
            ],
            |row| row.get(0),
        )?;
        if active_tasks >= capacity.max_active_workers as i64 {
            return Err(LedgerError::CapacityExhausted {
                scope: "global",
                limit: capacity.max_active_workers as u64,
            });
        }
        let expires_at = now.saturating_add(request.ttl_seconds);
        transaction.execute(
            "INSERT INTO launch_reservations
                (reservation_id, tick_key, project_id, task_id, workspace,
                 provider_slot, reserved_at, expires_at, released_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL)",
            params![
                reservation_id,
                request.tick_key,
                request.project_id,
                request.task_id,
                request.workspace,
                request.provider_slot,
                now as i64,
                expires_at as i64
            ],
        )?;
        let sequence = next_sequence(&transaction, &request.project_id)?;
        append_event(
            &transaction,
            &request.project_id,
            sequence,
            "runtime.capacity_reserved",
            Some(&request.task_id),
            &serde_json::json!({
                "reservationId": reservation_id,
                "tickKey": request.tick_key,
                "workspace": request.workspace,
                "providerSlot": request.provider_slot,
                "expiresAt": expires_at,
            }),
            now,
        )?;
        transaction.commit()?;
        Ok(LaunchReservation {
            reservation_id,
            tick_key: request.tick_key.clone(),
            project_id: request.project_id.clone(),
            task_id: request.task_id.clone(),
            workspace: request.workspace.clone(),
            provider_slot: request.provider_slot.clone(),
            reserved_at: now,
            expires_at,
            released_at: None,
        })
    }

    /// Read one launch reservation.
    pub fn launch_reservation(
        &self,
        reservation_id: &str,
    ) -> Result<Option<LaunchReservation>, LedgerError> {
        let connection = self.lock_connection();
        let reservation = connection
            .query_row(
                &format!(
                    "SELECT {RESERVATION_COLUMNS} FROM launch_reservations WHERE reservation_id = ?1"
                ),
                params![reservation_id],
                row_to_reservation,
            )
            .optional()?;
        Ok(reservation)
    }

    /// Every reservation still holding capacity at `now`, oldest first.
    pub fn live_launch_reservations(
        &self,
        now: u64,
    ) -> Result<Vec<LaunchReservation>, LedgerError> {
        let connection = self.lock_connection();
        let mut statement = connection.prepare(&format!(
            "SELECT {RESERVATION_COLUMNS} FROM launch_reservations
             WHERE released_at IS NULL AND expires_at > ?1
             ORDER BY reserved_at, reservation_id"
        ))?;
        let rows = statement.query_map(params![now as i64], row_to_reservation)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Release one reservation because its launch intent is committed or its
    /// launch was abandoned.
    ///
    /// Returns `false` when the reservation was already released.
    pub fn release_launch_reservation(
        &self,
        reservation_id: &str,
        now: u64,
    ) -> Result<bool, LedgerError> {
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let released = transaction.execute(
            "UPDATE launch_reservations SET released_at = ?2
             WHERE reservation_id = ?1 AND released_at IS NULL",
            params![reservation_id, now as i64],
        )?;
        transaction.commit()?;
        Ok(released > 0)
    }

    /// Release every reservation whose window closed at `now`.
    pub fn release_expired_launch_reservations(&self, now: u64) -> Result<usize, LedgerError> {
        let mut connection = self.lock_connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let released = transaction.execute(
            "UPDATE launch_reservations SET released_at = ?1
             WHERE released_at IS NULL AND expires_at <= ?1",
            params![now as i64],
        )?;
        transaction.commit()?;
        Ok(released)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheduler::TaskScheduler;

    fn request(task: &str) -> LaunchReservationRequest {
        LaunchReservationRequest {
            tick_key: "tick-1".to_owned(),
            project_id: "p".to_owned(),
            task_id: task.to_owned(),
            workspace: format!("workspace/{task}"),
            provider_slot: Some("profile-1".to_owned()),
            ttl_seconds: 60,
        }
    }

    #[test]
    fn a_reservation_is_durable_until_it_is_released() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        TaskScheduler::new(&ledger)
            .admit("p", "t", "goal")
            .expect("task");
        let capacity = WorkerLaunchCapacity::default();
        let reservation = ledger
            .reserve_launch_capacity(&request("t"), 1_000, &capacity)
            .expect("reserve");
        assert_eq!(reservation.expires_at, 1_060);
        assert!(reservation.is_live_at(1_000));
        assert_eq!(
            ledger.live_launch_reservations(1_000).expect("live").len(),
            1
        );
        assert!(
            ledger
                .release_launch_reservation(&reservation.reservation_id, 1_010)
                .expect("release")
        );
        assert!(
            ledger
                .live_launch_reservations(1_010)
                .expect("live")
                .is_empty()
        );
        assert!(
            !ledger
                .release_launch_reservation(&reservation.reservation_id, 1_020)
                .expect("idempotent release")
        );
    }

    #[test]
    fn a_reservation_expires_without_a_release() {
        let ledger = Ledger::open_in_memory().expect("ledger");
        TaskScheduler::new(&ledger)
            .admit("p", "t", "goal")
            .expect("task");
        let capacity = WorkerLaunchCapacity::default();
        ledger
            .reserve_launch_capacity(&request("t"), 1_000, &capacity)
            .expect("reserve");
        assert!(
            ledger
                .live_launch_reservations(1_060)
                .expect("live")
                .is_empty()
        );
        assert_eq!(
            ledger
                .release_expired_launch_reservations(1_060)
                .expect("expire"),
            1
        );
    }
}
