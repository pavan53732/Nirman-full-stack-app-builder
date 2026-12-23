//! Event-stream replay and snapshot cutover (build spec §76.3; milestone
//! M115).
//!
//! A reconnecting client presents the last durable sequence it holds. The
//! supervisor answers with one snapshot cutover: the project's current task
//! projection together with the events strictly after the client's cursor, both
//! taken at one revision. The client acknowledges the highest contiguous
//! sequence; it cannot fill a gap from local state.
//!
//! Three rules make the cutover safe:
//!
//! - **Contiguity.** The returned events are consecutive from `cursor + 1`. A
//!   gap pauses advancement and asks for a fresh snapshot ([`ReplayStatus::Gap`]).
//! - **Atomicity.** The snapshot revision equals the sequence after the last
//!   returned event. The plan is re-read until the revision stops moving, so a
//!   concurrent command cannot leave the snapshot and its events from different
//!   revisions. If it never settles, nothing advances ([`ReplayStatus::RetryRequired`]).
//! - **No fabrication.** A cursor ahead of the durable head is reported, not
//!   clamped, and no event is invented to fill either case.

use nirman_control_plane::{EventRecord, Ledger, LedgerError, TaskRecord};

/// How many times a cutover is re-read before it reports instability.
pub const SNAPSHOT_ATTEMPTS: usize = 3;

/// One client's replay request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayRequest {
    /// The project the connection is bound to.
    pub project_id: String,
    /// The last durable sequence the client holds.
    pub after_sequence: u64,
}

/// What the replay produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayStatus {
    /// The client already holds the durable head; nothing is replayed.
    UpToDate,
    /// A contiguous run of events was replayed.
    Replayed,
    /// The events do not start at `expected`; the client must resnapshot.
    ///
    /// This is the typed recovery response of build spec §76.3 and corresponds
    /// to `UIErrorCode::ReplayGap`.
    Gap {
        /// The next sequence the client needs.
        expected: u64,
        /// The first sequence actually available.
        next_available: u64,
    },
    /// The client's cursor is beyond the durable head; it holds events this
    /// project never produced and must resnapshot.
    CursorAhead {
        /// The client's cursor.
        cursor: u64,
        /// The durable head.
        head: u64,
    },
    /// A concurrent writer kept moving the head during the cutover; retry.
    RetryRequired,
}

impl ReplayStatus {
    /// The stable token of the status.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UpToDate => "UP_TO_DATE",
            Self::Replayed => "REPLAYED",
            Self::Gap { .. } => "GAP",
            Self::CursorAhead { .. } => "CURSOR_AHEAD",
            Self::RetryRequired => "RETRY_REQUIRED",
        }
    }

    /// Whether the client may advance its projection from this plan.
    pub fn advances(self) -> bool {
        matches!(self, Self::UpToDate | Self::Replayed)
    }
}

/// One atomic snapshot cutover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayPlan {
    /// The project the plan belongs to.
    pub project_id: String,
    /// The client's cursor.
    pub cursor: u64,
    /// The revision the snapshot and the events share.
    pub snapshot_revision: u64,
    /// The task projection at the cutover.
    pub tasks: Vec<TaskRecord>,
    /// The contiguous events after the cursor, or none when advancement is
    /// paused.
    pub events: Vec<EventRecord>,
    /// The outcome.
    pub status: ReplayStatus,
}

impl ReplayPlan {
    /// The presentation-facing summary carried beside the events.
    pub fn summary(&self) -> serde_json::Value {
        let mut summary = serde_json::json!({
            "cursor": self.cursor,
            "snapshotRevision": self.snapshot_revision,
            "status": self.status.as_str(),
            "advancesProjection": self.status.advances(),
        });
        if let ReplayStatus::Gap {
            expected,
            next_available,
        } = self.status
        {
            summary["expectedSequence"] = expected.into();
            summary["nextAvailableSequence"] = next_available.into();
            summary["recoveryAction"] = "RESNAPSHOT".into();
        }
        if let ReplayStatus::CursorAhead { cursor, head } = self.status {
            summary["cursor"] = cursor.into();
            summary["durableHead"] = head.into();
            summary["recoveryAction"] = "RESNAPSHOT".into();
        }
        if self.status == ReplayStatus::RetryRequired {
            summary["recoveryAction"] = "RETRY_REPLAY".into();
        }
        summary
    }
}

/// Plan one replay from `ledger`.
///
/// The plan is read at a single revision: the head is read, the snapshot and
/// the events up to that head are read, and the head is confirmed unchanged. A
/// moving head is retried a bounded number of times and then reported as
/// [`ReplayStatus::RetryRequired`] with no events, so a client never accepts a
/// snapshot and a cursor from different revisions.
pub fn plan_replay(ledger: &Ledger, request: &ReplayRequest) -> Result<ReplayPlan, LedgerError> {
    for _ in 0..SNAPSHOT_ATTEMPTS {
        let head = ledger.projection_revision(&request.project_id)?;
        let tasks = ledger.tasks_for_project(&request.project_id)?;
        if request.after_sequence > head {
            return Ok(ReplayPlan {
                project_id: request.project_id.clone(),
                cursor: request.after_sequence,
                snapshot_revision: head,
                tasks,
                events: Vec::new(),
                status: ReplayStatus::CursorAhead {
                    cursor: request.after_sequence,
                    head,
                },
            });
        }
        let events: Vec<EventRecord> = ledger
            .events_after(&request.project_id, request.after_sequence)?
            .into_iter()
            .filter(|event| event.sequence <= head)
            .collect();
        if ledger.projection_revision(&request.project_id)? != head {
            continue;
        }
        let status = classify(request.after_sequence, head, &events);
        let (events, status) = match status {
            ReplayStatus::Gap { .. } => (Vec::new(), status),
            other => (events, other),
        };
        return Ok(ReplayPlan {
            project_id: request.project_id.clone(),
            cursor: request.after_sequence,
            snapshot_revision: head,
            tasks,
            events,
            status,
        });
    }
    Ok(ReplayPlan {
        project_id: request.project_id.clone(),
        cursor: request.after_sequence,
        snapshot_revision: ledger.projection_revision(&request.project_id)?,
        tasks: ledger.tasks_for_project(&request.project_id)?,
        events: Vec::new(),
        status: ReplayStatus::RetryRequired,
    })
}

/// Classify a read of the events after `cursor` at `head`.
fn classify(cursor: u64, head: u64, events: &[EventRecord]) -> ReplayStatus {
    if events.is_empty() {
        return if cursor == head {
            ReplayStatus::UpToDate
        } else {
            // Every append takes `MAX(sequence) + 1`, so a non-empty range
            // cannot read as empty below the head. Treat it as a gap rather
            // than as up-to-date: advancing on an empty read would silently
            // skip durable events.
            ReplayStatus::Gap {
                expected: cursor + 1,
                next_available: head + 1,
            }
        };
    }
    for (expected, event) in (cursor + 1..).zip(events) {
        if event.sequence != expected {
            return ReplayStatus::Gap {
                expected,
                next_available: event.sequence,
            };
        }
    }
    ReplayStatus::Replayed
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_control_plane::TaskScheduler;

    fn ledger() -> Ledger {
        Ledger::open_in_memory().expect("in-memory ledger")
    }

    fn request(after: u64) -> ReplayRequest {
        ReplayRequest {
            project_id: "project-a".to_owned(),
            after_sequence: after,
        }
    }

    #[test]
    fn a_reconnect_replays_every_event_after_the_cursor() {
        let ledger = ledger();
        TaskScheduler::new(&ledger)
            .start("project-a", "task-1", "goal")
            .expect("start");
        let head = ledger.projection_revision("project-a").expect("head");
        assert!(head > 0);

        let plan = plan_replay(&ledger, &request(0)).expect("plan");
        assert_eq!(plan.status, ReplayStatus::Replayed);
        assert_eq!(plan.snapshot_revision, head);
        assert_eq!(plan.events.len(), head as usize);
        assert_eq!(plan.events[0].sequence, 1);
        assert_eq!(plan.events.last().expect("last").sequence, head);
        assert_eq!(plan.tasks.len(), 1);
        assert!(plan.status.advances());
        assert_eq!(plan.summary()["status"], "REPLAYED");

        // A cursor at the head is up to date and replays nothing.
        let current = plan_replay(&ledger, &request(head)).expect("plan");
        assert_eq!(current.status, ReplayStatus::UpToDate);
        assert!(current.events.is_empty());
        assert_eq!(current.snapshot_revision, head);
    }

    #[test]
    fn a_cursor_ahead_of_the_head_is_reported_not_clamped() {
        let ledger = ledger();
        TaskScheduler::new(&ledger)
            .start("project-a", "task-1", "goal")
            .expect("start");
        let head = ledger.projection_revision("project-a").expect("head");
        let plan = plan_replay(&ledger, &request(head + 5)).expect("plan");
        assert_eq!(
            plan.status,
            ReplayStatus::CursorAhead {
                cursor: head + 5,
                head
            }
        );
        assert!(plan.events.is_empty());
        assert!(!plan.status.advances());
        assert_eq!(plan.summary()["recoveryAction"], "RESNAPSHOT");
    }

    #[test]
    fn a_sequence_gap_pauses_advancement_and_returns_no_events() {
        let ledger = ledger();
        for task in ["task-1", "task-2"] {
            TaskScheduler::new(&ledger)
                .start("project-a", task, "goal")
                .expect("start");
        }
        let head = ledger.projection_revision("project-a").expect("head");
        // A cursor inside the range whose next sequence is not available:
        // asking after sequence 0 when the durable log starts at 2 models a
        // retention boundary. The real ledger is contiguous, so the gap is
        // forced through classification.
        let events = ledger.events_after("project-a", 1).expect("events");
        assert_eq!(events[0].sequence, 2);
        let status = classify(0, head, &events);
        assert_eq!(
            status,
            ReplayStatus::Gap {
                expected: 1,
                next_available: 2
            }
        );
        assert_eq!(status.as_str(), "GAP");
        assert!(!status.advances());
    }

    #[test]
    fn an_empty_read_below_the_head_is_a_gap_not_an_advance() {
        assert_eq!(
            classify(3, 9, &[]),
            ReplayStatus::Gap {
                expected: 4,
                next_available: 10
            }
        );
        assert_eq!(classify(9, 9, &[]), ReplayStatus::UpToDate);
    }

    #[test]
    fn an_internal_gap_is_detected_at_the_missing_sequence() {
        let ledger = ledger();
        TaskScheduler::new(&ledger)
            .start("project-a", "task-1", "goal")
            .expect("start");
        let mut events = ledger.events_after("project-a", 0).expect("events");
        events.remove(0);
        assert_eq!(
            classify(0, 3, &events),
            ReplayStatus::Gap {
                expected: 1,
                next_available: 2
            }
        );
    }
}
