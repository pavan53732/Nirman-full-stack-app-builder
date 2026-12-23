//! The worker execution loop: one deterministic step per supervisor message
//! (TA §57.11; `nirman-schemas.md` §2.90; milestones M5, M8, M24, M25).
//!
//! The loop owns no authority. It routes each supervisor-to-worker kind to its
//! defined effect: the reasoning driver produces the typed worker messages for
//! the cycle kinds, `CANCEL` is answered with `CANCEL_ACK`, `CLOSE`/`FENCE`/
//! `REPLACE` end the incarnation with an `EXIT`, and `PAUSE`/`RESUME` suspend
//! and resume reasoning while the connection keeps serving. Heartbeats are
//! generated independently of the suspension state, so liveness signalling
//! never stops while the worker is paused.
//!
//! # Protocol gaps recorded here, not invented around
//!
//! - `RECONCILE` and `RECOVER` are supervisor-to-worker kinds, but the
//!   protocol defines no worker-to-supervisor acknowledgement for either:
//!   TA §57.11 lists the worker kinds as "HELLO, HEARTBEAT, MODEL_CALL,
//!   PROPOSAL, CAPABILITY_QUERY, REASONING_ARTIFACT, DELIBERATION_RECORD,
//!   CANCEL_ACK, and EXIT". The loop therefore keeps serving and emits
//!   nothing for them rather than inventing a response kind.
//! - The canonical documents do not state what happens to non-control
//!   messages that arrive while a worker is paused, nor what exit code
//!   `FENCE` and `REPLACE` carry. This module defers such messages in a
//!   bounded queue (replayed on `RESUME`) and uses the binary's documented
//!   exit-code table; both are implementation choices under those gaps.

use std::collections::VecDeque;

use nirman_agents::connection::{ConnectionDecision, WorkerConnectionDriver, WorkerOutbound};
use nirman_worker_ipc::{SupervisorMessage, SupervisorToWorkerKind, WorkerIpcError, WorkerMessage};

use crate::mapping;
use crate::{EXIT_WORKER_FAILURE, SupervisorAction, classify};

/// How many non-control messages may wait while the worker is paused.
///
/// The bound is a physical resource limit, not a work budget: a supervisor
/// that keeps pushing cycle traffic at a paused worker cannot grow the
/// worker's memory without limit. Exceeding it ends the incarnation with a
/// typed `EXIT` instead of dropping messages silently.
const MAX_DEFERRED_WHILE_PAUSED: usize = 64;

/// The worker side of one connection, as a pure state machine.
///
/// Every method is deterministic in its inputs: the async loop in `main`
/// supplies the transport, and the tests drive the same state with scripted
/// supervisor messages.
#[derive(Debug)]
pub(crate) struct LoopState {
    lease_id: String,
    attempt_id: String,
    driver: WorkerConnectionDriver,
    /// Reasoning messages received while paused, replayed in order on resume.
    deferred: VecDeque<SupervisorMessage>,
    heartbeat_sequence: u64,
    exit_code: Option<u8>,
}

impl LoopState {
    /// Create the loop for one lease and attempt.
    pub(crate) fn new(lease_id: &str, attempt_id: &str) -> Self {
        Self {
            lease_id: lease_id.to_owned(),
            attempt_id: attempt_id.to_owned(),
            driver: WorkerConnectionDriver::new(lease_id, attempt_id),
            deferred: VecDeque::new(),
            heartbeat_sequence: 0,
            exit_code: None,
        }
    }

    /// The exit code once the loop has ended, or `None` while it continues.
    pub(crate) fn exit_code(&self) -> Option<u8> {
        self.exit_code
    }

    /// Build the next `HEARTBEAT`.
    ///
    /// Heartbeats are liveness signals: the connection emits them on their
    /// interval whether or not the worker is paused (TA §57.11).
    pub(crate) fn heartbeat(&mut self) -> WorkerMessage {
        self.heartbeat_sequence += 1;
        WorkerMessage::heartbeat(&self.lease_id, &self.attempt_id, self.heartbeat_sequence, 0)
    }

    /// Handle one supervisor message.
    ///
    /// Returns the typed worker messages the connection must write, in order.
    /// An empty result means the message has no defined worker response. When
    /// [`LoopState::exit_code`] becomes `Some`, the returned list ends with the
    /// `EXIT` and the connection stops after writing it.
    pub(crate) fn receive(
        &mut self,
        message: SupervisorMessage,
    ) -> Result<Vec<WorkerMessage>, WorkerIpcError> {
        if self.exit_code.is_some() {
            return Ok(Vec::new());
        }
        match classify(message.kind) {
            SupervisorAction::Continue => self.on_continue(message),
            SupervisorAction::AcknowledgeCancel => {
                // CANCEL abandons the cycle; work deferred from it is stale.
                self.deferred.clear();
                let decision = self.driver.decide(&message);
                self.serialize(decision)
            }
            SupervisorAction::Stop { reason, exit_code } => {
                let exit = WorkerMessage::exit(
                    &self.lease_id,
                    &self.attempt_id,
                    reason,
                    i32::from(exit_code),
                );
                self.exit_code = Some(exit_code);
                Ok(vec![exit])
            }
        }
    }

    /// Handle a kind whose connection effect is "continue".
    fn on_continue(
        &mut self,
        message: SupervisorMessage,
    ) -> Result<Vec<WorkerMessage>, WorkerIpcError> {
        match message.kind {
            SupervisorToWorkerKind::Pause => {
                // The driver records the suspension; the connection (and the
                // heartbeat branch) keeps running.
                let _ = self.driver.decide(&message);
                Ok(Vec::new())
            }
            SupervisorToWorkerKind::Resume => {
                let _ = self.driver.decide(&message);
                self.drain_deferred()
            }
            SupervisorToWorkerKind::PlanSuperseded => {
                let _ = self.driver.decide(&message);
                // Deferred work belongs to the superseded plan and must never
                // run after it.
                self.deferred.clear();
                Ok(Vec::new())
            }
            SupervisorToWorkerKind::Decision => {
                // A decision is authoritative even while paused: terminate
                // and pause are honored. A re-grounding decision (continue,
                // repair, replan, delegate, branch) starts a new cycle, so
                // messages deferred from the old one are discarded.
                let decision = self.driver.decide(&message);
                let token = message
                    .payload
                    .get("decision")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default();
                if !token.eq_ignore_ascii_case("pause") && !token.eq_ignore_ascii_case("terminate")
                {
                    self.deferred.clear();
                }
                self.serialize(decision)
            }
            SupervisorToWorkerKind::Reconcile | SupervisorToWorkerKind::Recover => {
                // No acknowledgement kind is defined for these requests (see
                // the module note); keep serving rather than invent one.
                let _ = self.driver.decide(&message);
                Ok(Vec::new())
            }
            kind if self.driver.is_suspended() && drives_reasoning(kind) => self.defer(message),
            _ => {
                let decision = self.driver.decide(&message);
                self.serialize(decision)
            }
        }
    }

    /// Hold one reasoning message until `RESUME`.
    fn defer(&mut self, message: SupervisorMessage) -> Result<Vec<WorkerMessage>, WorkerIpcError> {
        if self.deferred.len() >= MAX_DEFERRED_WHILE_PAUSED {
            let exit = WorkerMessage::exit(
                &self.lease_id,
                &self.attempt_id,
                "PAUSE_BACKLOG_EXCEEDED",
                i32::from(EXIT_WORKER_FAILURE),
            );
            self.exit_code = Some(EXIT_WORKER_FAILURE);
            return Ok(vec![exit]);
        }
        self.deferred.push_back(message);
        Ok(Vec::new())
    }

    /// Replay deferred messages in arrival order after a resume.
    fn drain_deferred(&mut self) -> Result<Vec<WorkerMessage>, WorkerIpcError> {
        let mut outbound = Vec::new();
        while !self.driver.is_suspended() {
            let Some(message) = self.deferred.pop_front() else {
                break;
            };
            let decision = self.driver.decide(&message);
            outbound.extend(self.serialize(decision)?);
            if self.exit_code.is_some() {
                self.deferred.clear();
                break;
            }
        }
        Ok(outbound)
    }

    /// Render one driver decision as typed worker messages.
    fn serialize(
        &mut self,
        decision: ConnectionDecision,
    ) -> Result<Vec<WorkerMessage>, WorkerIpcError> {
        match decision {
            ConnectionDecision::AwaitSupervisor => Ok(Vec::new()),
            ConnectionDecision::Emit(outbound) => outbound
                .iter()
                .map(|outbound| {
                    mapping::to_worker_message(&self.lease_id, &self.attempt_id, outbound)
                })
                .collect(),
            ConnectionDecision::Terminate(outbound) => {
                let exit_code = match outbound.as_ref() {
                    WorkerOutbound::Exit { exit_code, .. } => {
                        u8::try_from(*exit_code).unwrap_or(EXIT_WORKER_FAILURE)
                    }
                    _ => EXIT_WORKER_FAILURE,
                };
                let message =
                    mapping::to_worker_message(&self.lease_id, &self.attempt_id, &outbound)?;
                self.exit_code = Some(exit_code);
                Ok(vec![message])
            }
        }
    }
}

/// Whether a kind carries cycle work that must wait while the worker is paused.
fn drives_reasoning(kind: SupervisorToWorkerKind) -> bool {
    matches!(
        kind,
        SupervisorToWorkerKind::CycleInput
            | SupervisorToWorkerKind::ModelEvent
            | SupervisorToWorkerKind::ProposalResult
            | SupervisorToWorkerKind::CapabilityAnswer
    )
}

/// A table of every kind's connection effect, for the exhaustive mapping test.
#[cfg(test)]
const fn documented_action(kind: SupervisorToWorkerKind) -> SupervisorAction {
    match kind {
        SupervisorToWorkerKind::Cancel => SupervisorAction::AcknowledgeCancel,
        SupervisorToWorkerKind::Close => SupervisorAction::Stop {
            reason: "CLOSE",
            exit_code: crate::EXIT_OK,
        },
        SupervisorToWorkerKind::Fence => SupervisorAction::Stop {
            reason: "FENCE",
            exit_code: crate::EXIT_LEASE_LOST,
        },
        SupervisorToWorkerKind::Replace => SupervisorAction::Stop {
            reason: "REPLACE",
            exit_code: crate::EXIT_LEASE_LOST,
        },
        SupervisorToWorkerKind::Welcome
        | SupervisorToWorkerKind::CycleInput
        | SupervisorToWorkerKind::ModelEvent
        | SupervisorToWorkerKind::ProposalResult
        | SupervisorToWorkerKind::CapabilityAnswer
        | SupervisorToWorkerKind::Decision
        | SupervisorToWorkerKind::Pause
        | SupervisorToWorkerKind::Resume
        | SupervisorToWorkerKind::PlanSuperseded
        | SupervisorToWorkerKind::Reconcile
        | SupervisorToWorkerKind::Recover => SupervisorAction::Continue,
    }
}

#[cfg(test)]
mod tests {
    use nirman_worker_ipc::WorkerToSupervisorKind;

    use super::*;
    use crate::{EXIT_LEASE_LOST, EXIT_OK};

    fn message(json: &str) -> SupervisorMessage {
        SupervisorMessage::decode(json.as_bytes()).expect("decode")
    }

    fn cycle_input(extra: &str) -> SupervisorMessage {
        message(&format!(
            r#"{{"kind":"CYCLE_INPUT","payload":{{"cycleId":"c1","taskId":"t1","goal":"g"{extra}}}}}"#
        ))
    }

    fn model_event(sequence: u64, content: &str) -> SupervisorMessage {
        message(&format!(
            r#"{{"kind":"MODEL_EVENT","payload":{{"requestId":"r1","sequence":{sequence},"type":"started","content":{content}}}}}"#
        ))
    }

    fn completed(sequence: u64) -> SupervisorMessage {
        message(&format!(
            r#"{{"kind":"MODEL_EVENT","payload":{{"requestId":"r1","sequence":{sequence},"type":"completed"}}}}"#
        ))
    }

    fn kinds(messages: &[WorkerMessage]) -> Vec<WorkerToSupervisorKind> {
        messages.iter().map(|message| message.kind).collect()
    }

    /// Drive a complete cycle up to the proposal result.
    fn drive_to_proposal(state: &mut LoopState) -> String {
        assert!(matches!(
            state.receive(cycle_input("")).expect("cycle").as_slice(),
            [WorkerMessage {
                kind: WorkerToSupervisorKind::ModelCall,
                ..
            }]
        ));
        for (sequence, content) in [
            (
                1,
                r#"{"kind":"strategy","strategy":"patch","rationale":"evidence"}"#,
            ),
            (
                2,
                r#"{"kind":"evidence","evidenceId":"ev-1","summary":"shown"}"#,
            ),
            (3, r#"{"kind":"confidence","value":0.8}"#),
            (
                4,
                r#"{"kind":"action","actionKind":"observation","capabilityId":"read_file","arguments":[]}"#,
            ),
        ] {
            assert!(
                state
                    .receive(model_event(sequence, content))
                    .expect("event")
                    .is_empty()
            );
        }
        let outbound = state.receive(completed(5)).expect("completed");
        assert_eq!(
            kinds(&outbound),
            [
                WorkerToSupervisorKind::ReasoningArtifact,
                WorkerToSupervisorKind::Proposal
            ]
        );
        outbound[1].payload["proposalId"]
            .as_str()
            .expect("proposal id")
            .to_owned()
    }

    #[test]
    fn every_supervisor_kind_maps_to_its_documented_connection_effect() {
        for kind in SupervisorToWorkerKind::ALL {
            assert_eq!(classify(kind), documented_action(kind), "{kind:?}");
        }
    }

    #[test]
    fn welcome_after_the_handshake_produces_nothing() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        assert!(
            state
                .receive(message(r#"{"kind":"WELCOME"}"#))
                .expect("welcome")
                .is_empty()
        );
        assert!(state.exit_code().is_none());
    }

    #[test]
    fn cycle_input_emits_a_model_call_carrying_the_envelope_identity() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        let outbound = state.receive(cycle_input("")).expect("cycle");
        assert_eq!(kinds(&outbound), [WorkerToSupervisorKind::ModelCall]);
        assert_eq!(outbound[0].lease_id, "lease-1");
        assert_eq!(outbound[0].attempt_id, "attempt-1");
    }

    #[test]
    fn model_events_stream_until_the_cycle_completes() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        drive_to_proposal(&mut state);
        assert!(state.exit_code().is_none());
    }

    #[test]
    fn proposal_result_regrounds_the_worker_for_the_next_cycle() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        let proposal_id = drive_to_proposal(&mut state);
        assert!(
            state
                .receive(message(&format!(
                    r#"{{"kind":"PROPOSAL_RESULT","payload":{{"proposalId":"{proposal_id}","decision":"GRANTED"}}}}"#
                )))
                .expect("result")
                .is_empty()
        );
        // A fresh cycle is accepted, proving the proposal phase was left.
        assert_eq!(
            kinds(&state.receive(cycle_input("")).expect("next cycle")),
            [WorkerToSupervisorKind::ModelCall]
        );
    }

    #[test]
    fn capability_answer_releases_the_pending_model_call() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        let query = state
            .receive(cycle_input(r#","requiredCapabilities":["read_file"]"#))
            .expect("query");
        assert_eq!(kinds(&query), [WorkerToSupervisorKind::CapabilityQuery]);
        let call = state
            .receive(message(
                r#"{"kind":"CAPABILITY_ANSWER","payload":{"granted":["read_file"]}}"#,
            ))
            .expect("answer");
        assert_eq!(kinds(&call), [WorkerToSupervisorKind::ModelCall]);
    }

    #[test]
    fn decision_terminate_ends_with_a_zero_exit() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        let outbound = state
            .receive(message(
                r#"{"kind":"DECISION","payload":{"decision":"terminate"}}"#,
            ))
            .expect("decision");
        assert_eq!(kinds(&outbound), [WorkerToSupervisorKind::Exit]);
        assert_eq!(outbound[0].payload["reason"], "DECISION_TERMINATE");
        assert_eq!(outbound[0].payload["exitCode"], 0);
        assert_eq!(state.exit_code(), Some(EXIT_OK));
    }

    #[test]
    fn decision_continue_discards_deferred_work() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        state
            .receive(cycle_input(r#","requiredCapabilities":["read_file"]"#))
            .expect("query");
        state
            .receive(message(r#"{"kind":"PAUSE"}"#))
            .expect("pause");
        state
            .receive(message(
                r#"{"kind":"CAPABILITY_ANSWER","payload":{"granted":["read_file"]}}"#,
            ))
            .expect("deferred answer");
        state
            .receive(message(
                r#"{"kind":"DECISION","payload":{"decision":"continue"}}"#,
            ))
            .expect("decision");
        let outbound = state
            .receive(message(r#"{"kind":"RESUME"}"#))
            .expect("resume");
        assert!(
            outbound.is_empty(),
            "the pre-decision answer must not replay: {outbound:?}"
        );
    }

    #[test]
    fn pause_defers_reasoning_messages_until_resume() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        state
            .receive(cycle_input(r#","requiredCapabilities":["read_file"]"#))
            .expect("query");
        assert!(
            state
                .receive(message(r#"{"kind":"PAUSE"}"#))
                .expect("pause")
                .is_empty()
        );
        assert!(state.driver.is_suspended());
        assert!(
            state
                .receive(message(
                    r#"{"kind":"CAPABILITY_ANSWER","payload":{"granted":["read_file"]}}"#,
                ))
                .expect("deferred")
                .is_empty()
        );
        let replayed = state
            .receive(message(r#"{"kind":"RESUME"}"#))
            .expect("resume");
        assert_eq!(kinds(&replayed), [WorkerToSupervisorKind::ModelCall]);
        assert!(!state.driver.is_suspended());
    }

    #[test]
    fn control_messages_are_served_while_paused() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        state
            .receive(message(r#"{"kind":"PAUSE"}"#))
            .expect("pause");

        let ack = state
            .receive(message(
                r#"{"kind":"CANCEL","payload":{"correlationId":"corr-1"}}"#,
            ))
            .expect("cancel");
        assert_eq!(kinds(&ack), [WorkerToSupervisorKind::CancelAck]);
        assert_eq!(ack[0].payload["correlationId"], "corr-1");

        let exit = state
            .receive(message(r#"{"kind":"CLOSE"}"#))
            .expect("close");
        assert_eq!(kinds(&exit), [WorkerToSupervisorKind::Exit]);
        assert_eq!(state.exit_code(), Some(EXIT_OK));
    }

    #[test]
    fn cancel_discards_deferred_work_and_keeps_the_connection() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        state
            .receive(cycle_input(r#","requiredCapabilities":["read_file"]"#))
            .expect("query");
        state
            .receive(message(r#"{"kind":"PAUSE"}"#))
            .expect("pause");
        state
            .receive(message(
                r#"{"kind":"CAPABILITY_ANSWER","payload":{"granted":["read_file"]}}"#,
            ))
            .expect("deferred");
        state
            .receive(message(r#"{"kind":"CANCEL"}"#))
            .expect("cancel");
        assert!(state.exit_code().is_none(), "cancel is not terminal");
        let outbound = state
            .receive(message(r#"{"kind":"RESUME"}"#))
            .expect("resume");
        assert!(outbound.is_empty(), "cancelled work must not replay");
    }

    #[test]
    fn close_exits_orderly() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        let outbound = state
            .receive(message(r#"{"kind":"CLOSE"}"#))
            .expect("close");
        assert_eq!(outbound[0].payload["reason"], "CLOSE");
        assert_eq!(outbound[0].payload["exitCode"], 0);
        assert_eq!(state.exit_code(), Some(EXIT_OK));
        // Nothing more is served after the exit.
        assert!(
            state
                .receive(cycle_input(""))
                .expect("after exit")
                .is_empty()
        );
    }

    #[test]
    fn fence_and_replace_end_the_incarnation_as_lease_lost() {
        for kind in ["FENCE", "REPLACE"] {
            let mut state = LoopState::new("lease-1", "attempt-1");
            let outbound = state
                .receive(message(&format!(r#"{{"kind":"{kind}"}}"#)))
                .expect("stop");
            assert_eq!(kinds(&outbound), [WorkerToSupervisorKind::Exit]);
            assert_eq!(outbound[0].payload["reason"], kind);
            assert_eq!(outbound[0].payload["exitCode"], 4);
            assert_eq!(state.exit_code(), Some(EXIT_LEASE_LOST));
        }
    }

    #[test]
    fn plan_superseded_discards_deferred_work() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        state
            .receive(cycle_input(r#","requiredCapabilities":["read_file"]"#))
            .expect("query");
        state
            .receive(message(r#"{"kind":"PAUSE"}"#))
            .expect("pause");
        state
            .receive(message(
                r#"{"kind":"CAPABILITY_ANSWER","payload":{"granted":["read_file"]}}"#,
            ))
            .expect("deferred");
        state
            .receive(message(r#"{"kind":"PLAN_SUPERSEDED"}"#))
            .expect("superseded");
        let outbound = state
            .receive(message(r#"{"kind":"RESUME"}"#))
            .expect("resume");
        assert!(outbound.is_empty(), "superseded work must not replay");
        // The loop is back at the start of a cycle.
        assert_eq!(
            kinds(&state.receive(cycle_input("")).expect("fresh cycle")),
            [WorkerToSupervisorKind::ModelCall]
        );
    }

    #[test]
    fn reconcile_and_recover_keep_serving_without_an_undefined_response() {
        for kind in ["RECONCILE", "RECOVER"] {
            let mut state = LoopState::new("lease-1", "attempt-1");
            assert!(
                state
                    .receive(message(&format!(r#"{{"kind":"{kind}"}}"#)))
                    .expect("control")
                    .is_empty(),
                "{kind} has no defined worker response kind"
            );
            assert!(state.exit_code().is_none());
            // The connection still serves the cycle protocol afterwards.
            assert_eq!(
                kinds(&state.receive(cycle_input("")).expect("cycle")),
                [WorkerToSupervisorKind::ModelCall]
            );
        }
    }

    #[test]
    fn heartbeat_sequence_is_monotonic_while_paused() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        state
            .receive(message(r#"{"kind":"PAUSE"}"#))
            .expect("pause");
        let first = state.heartbeat();
        let second = state.heartbeat();
        assert_eq!(first.kind, WorkerToSupervisorKind::Heartbeat);
        assert_eq!(first.payload["sequence"], 1);
        assert_eq!(second.payload["sequence"], 2);
        assert_eq!(first.lease_id, "lease-1");
        assert_eq!(first.attempt_id, "attempt-1");
    }

    #[test]
    fn pause_backlog_is_bounded() {
        let mut state = LoopState::new("lease-1", "attempt-1");
        state
            .receive(message(r#"{"kind":"PAUSE"}"#))
            .expect("pause");
        let mut last = Vec::new();
        for sequence in 0..=MAX_DEFERRED_WHILE_PAUSED {
            last = state
                .receive(model_event(
                    sequence as u64,
                    r#"{"kind":"confidence","value":0.5}"#,
                ))
                .expect("deferred");
        }
        assert_eq!(kinds(&last), [WorkerToSupervisorKind::Exit]);
        assert_eq!(last[0].payload["reason"], "PAUSE_BACKLOG_EXCEEDED");
        assert_eq!(state.exit_code(), Some(EXIT_WORKER_FAILURE));
    }
}
