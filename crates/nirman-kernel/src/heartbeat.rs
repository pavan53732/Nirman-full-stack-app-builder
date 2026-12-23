//! `LoopHeartbeat`: the ledger stamp every kernel transition writes
//! (build spec §29.4; SCHEMAS §1.78; ADR-226).
//!
//! A worker heartbeat proves that a process is alive; a `LoopHeartbeat` proves
//! that the loop is moving. Its `stateEntered` field carries the coarse build
//! spec §52.2 projection of the fine TA §71.4 cycle state (ADR-230), so the
//! supervisor's liveness scan and a `LOOP_HUNG` fingerprint can always name a
//! last coarse state.

use crate::cycle::{CoarseCycleState, CycleState, CycleTransition};

/// `LoopHeartbeat` (SCHEMAS §1.78; owner BS §29.4).
///
/// The record is stamped by every kernel transition and scanned by
/// `SupervisorLifecycle` (TA §57.4) on the worker-staleness schedule. It holds
/// no authority: it is liveness evidence, not a lifecycle transition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopHeartbeat {
    /// `heartbeatId`.
    pub heartbeat_id: String,
    /// `taskId`.
    pub task_id: String,
    /// `sessionId`.
    pub session_id: String,
    /// `agentInstanceId`.
    pub agent_instance_id: String,
    /// `loopId`.
    pub loop_id: String,
    /// `stateEntered`: the coarse BS §52.2 projection of the state entered.
    pub state_entered: CoarseCycleState,
    /// `eventSequence`.
    pub event_sequence: u64,
    /// `progressDelta`.
    ///
    /// GAP: SCHEMAS §1.78 declares no type for this field; TA §34.3 describes
    /// it as measured improvement. A signed magnitude is used.
    pub progress_delta: i64,
    /// `consecutiveEvidenceNotAcquired`: the run of `EVIDENCE_NOT_ACQUIRED`
    /// rejections for this worker (BS §29.4; threshold in BS §80.3).
    pub consecutive_evidence_not_acquired: u32,
    /// `stampedAt`.
    pub stamped_at: String,
}

impl LoopHeartbeat {
    /// The `stateEntered` a transition stamps: the coarse projection of the
    /// state it entered, or `None` for a terminal transition, which enters no
    /// cycle state.
    pub fn state_entered_for(transition: &CycleTransition) -> Option<CoarseCycleState> {
        transition.state_entered()
    }

    /// Whether this heartbeat is stamped for the state `state` enters.
    pub fn records(&self, state: CycleState) -> bool {
        state.coarse() == Some(self.state_entered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cycle::{CycleOutcome, CycleSignal, CycleStage};

    fn heartbeat(state_entered: CoarseCycleState) -> LoopHeartbeat {
        LoopHeartbeat {
            heartbeat_id: "heartbeat-1".to_owned(),
            task_id: "task-1".to_owned(),
            session_id: "session-1".to_owned(),
            agent_instance_id: "agent-1".to_owned(),
            loop_id: "loop-1".to_owned(),
            state_entered,
            event_sequence: 42,
            progress_delta: 1,
            consecutive_evidence_not_acquired: 0,
            stamped_at: "2026-12-16T00:00:00Z".to_owned(),
        }
    }

    #[test]
    fn state_entered_is_the_coarse_projection() {
        for stage in CycleStage::ALL {
            let transition = CycleTransition {
                from: CycleState::Stage(CycleStage::Observe),
                to: CycleState::Stage(stage),
                signal: CycleSignal::Observed,
            };
            assert_eq!(
                LoopHeartbeat::state_entered_for(&transition),
                Some(stage.coarse())
            );
            assert!(heartbeat(stage.coarse()).records(CycleState::Stage(stage)));
        }
    }

    #[test]
    fn terminal_transitions_stamp_no_coarse_state() {
        let transition = CycleTransition {
            from: CycleState::Stage(CycleStage::Decide),
            to: CycleState::Terminal(CycleOutcome::Completed),
            signal: CycleSignal::Observed,
        };
        assert_eq!(LoopHeartbeat::state_entered_for(&transition), None);
    }
}
