//! The worker end of `WorkerConnection`: a deterministic reducer from
//! supervisor messages to the next worker message (TA §3.5, §57.11).
//!
//! The reducer owns no authority. It never authorizes a proposal, writes the
//! ledger, or encodes a wire frame: [`WorkerOutbound`] names the message kind
//! and its typed body, and the `NirmanWorker.exe` entry point that owns a
//! serializer wraps it in the `WorkerMessage` envelope with the lease and
//! attempt identities. All decisions here are pure functions of the driver
//! state and the supervisor message, so a scripted sequence is reproducible.

use nirman_worker_ipc::{SupervisorMessage, SupervisorToWorkerKind, WorkerToSupervisorKind};

use crate::artifact::ReasoningArtifact;
use crate::cycle::CycleInput;
use crate::engine::{AgentReasoningEngine, CycleReasoner};
use crate::model_call::ModelCall;
use crate::model_event::{ModelEvent, ModelEventOutcome};
use crate::proposal::AgentProposal;
use crate::wire;

/// A `CAPABILITY_QUERY` body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityQuery {
    /// The capabilities the worker is asking about.
    pub requested: Vec<String>,
}

/// One worker-to-supervisor message the driver may emit.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkerOutbound {
    /// A request for a model call.
    ModelCall(ModelCall),
    /// A proposal for authorization.
    Proposal(AgentProposal),
    /// A structured reasoning artifact for durable commitment.
    ReasoningArtifact(ReasoningArtifact),
    /// A capability query.
    CapabilityQuery(CapabilityQuery),
    /// An acknowledgement of `CANCEL`.
    CancelAck {
        /// The correlation of the cancelled command, when it carried one.
        correlation_id: Option<String>,
    },
    /// The end of the worker's participation.
    Exit {
        /// Why the worker is leaving.
        reason: String,
        /// The process exit code.
        exit_code: i32,
    },
}

impl WorkerOutbound {
    /// The canonical worker-to-supervisor message kind.
    pub fn kind(&self) -> WorkerToSupervisorKind {
        match self {
            Self::ModelCall(_) => WorkerToSupervisorKind::ModelCall,
            Self::Proposal(_) => WorkerToSupervisorKind::Proposal,
            Self::ReasoningArtifact(_) => WorkerToSupervisorKind::ReasoningArtifact,
            Self::CapabilityQuery(_) => WorkerToSupervisorKind::CapabilityQuery,
            Self::CancelAck { .. } => WorkerToSupervisorKind::CancelAck,
            Self::Exit { .. } => WorkerToSupervisorKind::Exit,
        }
    }
}

/// What the driver is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerPhase {
    /// A `CYCLE_INPUT` may start a cycle.
    AwaitingCycleInput,
    /// A capability answer is needed before the model call can be sent.
    AwaitingCapabilityAnswer,
    /// Model events are streaming.
    AwaitingModelEvents,
    /// A proposal is awaiting the supervisor's result.
    AwaitingProposalResult,
}

impl WorkerPhase {
    /// A stable token for a log line or a protocol error.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AwaitingCycleInput => "AWAITING_CYCLE_INPUT",
            Self::AwaitingCapabilityAnswer => "AWAITING_CAPABILITY_ANSWER",
            Self::AwaitingModelEvents => "AWAITING_MODEL_EVENTS",
            Self::AwaitingProposalResult => "AWAITING_PROPOSAL_RESULT",
        }
    }
}

/// The deterministic next step.
#[derive(Debug, Clone, PartialEq)]
pub enum ConnectionDecision {
    /// Nothing is due; wait for the next supervisor message.
    AwaitSupervisor,
    /// Send these messages in order.
    Emit(Vec<WorkerOutbound>),
    /// The worker must end its participation with this `EXIT`.
    Terminate(Box<WorkerOutbound>),
}

impl ConnectionDecision {
    /// End the connection with one outbound message.
    pub fn terminate(outbound: WorkerOutbound) -> Self {
        Self::Terminate(Box::new(outbound))
    }
}

/// The worker-side connection reducer.
#[derive(Debug)]
pub struct WorkerConnectionDriver {
    lease_id: String,
    attempt_id: String,
    phase: WorkerPhase,
    reasoner: CycleReasoner,
    pending_model_call: Option<ModelCall>,
    pending_capability_request: Vec<String>,
    known_capabilities: Vec<String>,
    pending_proposal_id: Option<String>,
    suspended: bool,
}

impl WorkerConnectionDriver {
    /// Create a driver for one lease and attempt.
    pub fn new(lease_id: impl Into<String>, attempt_id: impl Into<String>) -> Self {
        Self {
            lease_id: lease_id.into(),
            attempt_id: attempt_id.into(),
            phase: WorkerPhase::AwaitingCycleInput,
            reasoner: CycleReasoner::new(),
            pending_model_call: None,
            pending_capability_request: Vec::new(),
            known_capabilities: Vec::new(),
            pending_proposal_id: None,
            suspended: false,
        }
    }

    /// The lease this driver serves.
    pub fn lease_id(&self) -> &str {
        &self.lease_id
    }

    /// The attempt this driver serves.
    pub fn attempt_id(&self) -> &str {
        &self.attempt_id
    }

    /// The current phase.
    pub fn phase(&self) -> WorkerPhase {
        self.phase
    }

    /// Whether the supervisor suspended the worker.
    pub fn is_suspended(&self) -> bool {
        self.suspended
    }

    /// Decide the next worker message for one supervisor message.
    pub fn decide(&mut self, message: &SupervisorMessage) -> ConnectionDecision {
        match message.kind {
            SupervisorToWorkerKind::Welcome
            | SupervisorToWorkerKind::Reconcile
            | SupervisorToWorkerKind::Recover => ConnectionDecision::AwaitSupervisor,
            SupervisorToWorkerKind::CycleInput => self.on_cycle_input(message),
            SupervisorToWorkerKind::ModelEvent => self.on_model_event(message),
            SupervisorToWorkerKind::ProposalResult => self.on_proposal_result(message),
            SupervisorToWorkerKind::CapabilityAnswer => self.on_capability_answer(message),
            SupervisorToWorkerKind::Decision => self.on_decision(message),
            SupervisorToWorkerKind::Pause => {
                self.suspended = true;
                ConnectionDecision::AwaitSupervisor
            }
            SupervisorToWorkerKind::Resume => {
                self.suspended = false;
                ConnectionDecision::AwaitSupervisor
            }
            SupervisorToWorkerKind::Cancel => {
                self.reset_cycle();
                ConnectionDecision::Emit(vec![WorkerOutbound::CancelAck {
                    correlation_id: message.correlation_id(),
                }])
            }
            SupervisorToWorkerKind::PlanSuperseded => {
                self.reset_cycle();
                ConnectionDecision::AwaitSupervisor
            }
            SupervisorToWorkerKind::Close => ConnectionDecision::terminate(exit("CLOSE", 0)),
            SupervisorToWorkerKind::Fence => ConnectionDecision::terminate(exit("FENCE", 0)),
            SupervisorToWorkerKind::Replace => ConnectionDecision::terminate(exit("REPLACE", 0)),
        }
    }

    /// Reset all cycle state and return to awaiting input.
    fn reset_cycle(&mut self) {
        self.reasoner.abort();
        self.phase = WorkerPhase::AwaitingCycleInput;
        self.pending_model_call = None;
        self.pending_capability_request.clear();
        self.pending_proposal_id = None;
    }

    /// A message arrived in the wrong phase.
    fn out_of_order(&self, actual: &str) -> ConnectionDecision {
        ConnectionDecision::terminate(exit(
            format!("{}_OUT_OF_ORDER:{actual}", self.phase.as_str()),
            1,
        ))
    }

    fn on_cycle_input(&mut self, message: &SupervisorMessage) -> ConnectionDecision {
        if self.phase != WorkerPhase::AwaitingCycleInput {
            return self.out_of_order("CYCLE_INPUT");
        }
        let input = match CycleInput::from_supervisor_message(message) {
            Ok(input) => input,
            Err(error) => return ConnectionDecision::terminate(exit(error.code(), 1)),
        };
        let model_call = self.reasoner.begin_cycle(&input);
        let missing: Vec<String> = input
            .required_capabilities
            .iter()
            .filter(|capability| !self.known_capabilities.contains(capability))
            .cloned()
            .collect();
        if missing.is_empty() {
            self.phase = WorkerPhase::AwaitingModelEvents;
            ConnectionDecision::Emit(vec![WorkerOutbound::ModelCall(model_call)])
        } else {
            self.pending_model_call = Some(model_call);
            self.pending_capability_request = missing.clone();
            self.phase = WorkerPhase::AwaitingCapabilityAnswer;
            ConnectionDecision::Emit(vec![WorkerOutbound::CapabilityQuery(CapabilityQuery {
                requested: missing,
            })])
        }
    }

    fn on_capability_answer(&mut self, message: &SupervisorMessage) -> ConnectionDecision {
        let mut granted = wire::field_strings(message, "granted");
        if granted.is_empty() {
            granted = wire::field_strings(message, "capabilities");
        }
        for capability in granted {
            if !self.known_capabilities.contains(&capability) {
                self.known_capabilities.push(capability);
            }
        }
        if self.phase != WorkerPhase::AwaitingCapabilityAnswer {
            return ConnectionDecision::AwaitSupervisor;
        }
        let admitted = self
            .pending_capability_request
            .iter()
            .all(|capability| self.known_capabilities.contains(capability));
        if admitted && let Some(model_call) = self.pending_model_call.take() {
            self.pending_capability_request.clear();
            self.phase = WorkerPhase::AwaitingModelEvents;
            return ConnectionDecision::Emit(vec![WorkerOutbound::ModelCall(model_call)]);
        }
        ConnectionDecision::AwaitSupervisor
    }

    fn on_model_event(&mut self, message: &SupervisorMessage) -> ConnectionDecision {
        if self.phase != WorkerPhase::AwaitingModelEvents {
            return self.out_of_order("MODEL_EVENT");
        }
        let event = match ModelEvent::from_supervisor_message(message) {
            Ok(event) => event,
            Err(error) => return ConnectionDecision::terminate(exit(error.code(), 1)),
        };
        match self.reasoner.observe(&event) {
            Err(error) => ConnectionDecision::terminate(exit(error.code(), 1)),
            Ok(ModelEventOutcome::Terminal) => match self.reasoner.finish_cycle() {
                Err(error) => ConnectionDecision::terminate(exit(error.code(), 1)),
                Ok(outcome) => {
                    let mut outbound = vec![WorkerOutbound::ReasoningArtifact(outcome.artifact)];
                    if let Some(proposal) = outcome.proposal {
                        self.pending_proposal_id = Some(proposal.proposal_id.clone());
                        outbound.push(WorkerOutbound::Proposal(proposal));
                        self.phase = WorkerPhase::AwaitingProposalResult;
                    } else {
                        self.phase = WorkerPhase::AwaitingCycleInput;
                    }
                    ConnectionDecision::Emit(outbound)
                }
            },
            Ok(_) => ConnectionDecision::AwaitSupervisor,
        }
    }

    fn on_proposal_result(&mut self, message: &SupervisorMessage) -> ConnectionDecision {
        let proposal_id = wire::field_str(message, "proposalId").unwrap_or_default();
        let matches_pending = match self.pending_proposal_id.as_deref() {
            Some(pending) => pending == proposal_id,
            // A supervisor that omits the identity still resolves the only
            // outstanding proposal; a stale identity is ignored.
            None => false,
        };
        if matches_pending || (proposal_id.is_empty() && self.pending_proposal_id.is_some()) {
            self.pending_proposal_id = None;
            self.phase = WorkerPhase::AwaitingCycleInput;
        }
        ConnectionDecision::AwaitSupervisor
    }

    fn on_decision(&mut self, message: &SupervisorMessage) -> ConnectionDecision {
        let decision = wire::field_str(message, "decision").unwrap_or_default();
        if decision.eq_ignore_ascii_case("terminate") {
            return ConnectionDecision::terminate(exit("DECISION_TERMINATE", 0));
        }
        if decision.eq_ignore_ascii_case("pause") {
            self.suspended = true;
            return ConnectionDecision::AwaitSupervisor;
        }
        // continue, repair, replan, delegate, and branch all re-ground the
        // worker with a new CYCLE_INPUT.
        self.reset_cycle();
        ConnectionDecision::AwaitSupervisor
    }
}

/// Build an `EXIT` outbound message.
fn exit(reason: impl Into<String>, exit_code: i32) -> WorkerOutbound {
    WorkerOutbound::Exit {
        reason: reason.into(),
        exit_code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(json: &str) -> SupervisorMessage {
        SupervisorMessage::decode(json.as_bytes()).expect("decode")
    }

    fn emitted(decision: ConnectionDecision) -> Vec<WorkerOutbound> {
        match decision {
            ConnectionDecision::Emit(outbound) => outbound,
            other => panic!("expected Emit, got {other:?}"),
        }
    }

    fn terminated(decision: ConnectionDecision) -> (String, i32) {
        match decision {
            ConnectionDecision::Terminate(outbound) => match *outbound {
                WorkerOutbound::Exit { reason, exit_code } => (reason, exit_code),
                other => panic!("expected Exit, got {other:?}"),
            },
            other => panic!("expected Terminate, got {other:?}"),
        }
    }

    fn cycle_input(extra: &str) -> SupervisorMessage {
        message(&format!(
            r#"{{"kind":"CYCLE_INPUT","payload":{{"cycleId":"c1","taskId":"t1","goal":"g"{extra}}}}}"#
        ))
    }

    fn artifact_event(sequence: u64, content: &str) -> SupervisorMessage {
        message(&format!(
            r#"{{"kind":"MODEL_EVENT","payload":{{"requestId":"r1","sequence":{sequence},"type":"started","content":{content}}}}}"#
        ))
    }

    #[test]
    fn a_cycle_input_without_capability_needs_emits_a_model_call() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        let outbound = emitted(driver.decide(&cycle_input("")));
        assert_eq!(outbound.len(), 1);
        assert_eq!(outbound[0].kind(), WorkerToSupervisorKind::ModelCall);
        assert_eq!(driver.phase(), WorkerPhase::AwaitingModelEvents);
    }

    #[test]
    fn a_required_capability_triggers_a_query_then_the_model_call() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        let outbound =
            emitted(driver.decide(&cycle_input(r#","requiredCapabilities":["read_file"]"#)));
        assert!(matches!(
            &outbound[0],
            WorkerOutbound::CapabilityQuery(query) if query.requested == ["read_file"]
        ));
        assert_eq!(driver.phase(), WorkerPhase::AwaitingCapabilityAnswer);

        // A partial answer does not admit the model call.
        assert_eq!(
            driver.decide(&message(
                r#"{"kind":"CAPABILITY_ANSWER","payload":{"granted":["other"]}}"#
            )),
            ConnectionDecision::AwaitSupervisor
        );
        assert_eq!(driver.phase(), WorkerPhase::AwaitingCapabilityAnswer);

        let outbound = emitted(driver.decide(&message(
            r#"{"kind":"CAPABILITY_ANSWER","payload":{"granted":["read_file"]}}"#,
        )));
        assert_eq!(outbound[0].kind(), WorkerToSupervisorKind::ModelCall);
        assert_eq!(driver.phase(), WorkerPhase::AwaitingModelEvents);
    }

    #[test]
    fn a_scripted_cycle_emits_artifact_then_proposal_then_exits() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        emitted(driver.decide(&cycle_input("")));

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
                r#"{"kind":"action","actionKind":"observation","capabilityId":"read_file","arguments":[{"name":"path","value":"src/main.kt"}]}"#,
            ),
        ] {
            assert_eq!(
                driver.decide(&artifact_event(sequence, content)),
                ConnectionDecision::AwaitSupervisor
            );
        }

        let outbound = emitted(driver.decide(&message(
            r#"{"kind":"MODEL_EVENT","payload":{"requestId":"r1","sequence":5,"type":"completed"}}"#,
        )));
        assert_eq!(outbound.len(), 2);
        assert_eq!(
            outbound[0].kind(),
            WorkerToSupervisorKind::ReasoningArtifact
        );
        assert_eq!(outbound[1].kind(), WorkerToSupervisorKind::Proposal);
        assert_eq!(driver.phase(), WorkerPhase::AwaitingProposalResult);

        let proposal_id = match &outbound[1] {
            WorkerOutbound::Proposal(proposal) => proposal.proposal_id.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            driver.decide(&message(&format!(
                r#"{{"kind":"PROPOSAL_RESULT","payload":{{"proposalId":"{proposal_id}","decision":"GRANTED"}}}}"#
            ))),
            ConnectionDecision::AwaitSupervisor
        );
        assert_eq!(driver.phase(), WorkerPhase::AwaitingCycleInput);

        let decision = driver.decide(&message(
            r#"{"kind":"DECISION","payload":{"decision":"terminate"}}"#,
        ));
        assert_eq!(terminated(decision), ("DECISION_TERMINATE".to_owned(), 0));
    }

    #[test]
    fn a_completed_event_carrying_content_finishes_the_cycle() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        emitted(driver.decide(&cycle_input("")));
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
        ] {
            driver.decide(&artifact_event(sequence, content));
        }
        // The terminal event also carries the proposed action. It must end the
        // cycle, not park the worker in AWAITING_MODEL_EVENTS.
        let outbound = emitted(driver.decide(&message(
            r#"{"kind":"MODEL_EVENT","payload":{"requestId":"r1","sequence":4,"type":"completed","content":{"kind":"action","actionKind":"observation","capabilityId":"read_file","arguments":[]}}}"#,
        )));
        assert_eq!(outbound.len(), 2);
        assert_eq!(
            outbound[0].kind(),
            WorkerToSupervisorKind::ReasoningArtifact
        );
        assert_eq!(outbound[1].kind(), WorkerToSupervisorKind::Proposal);
        assert_eq!(driver.phase(), WorkerPhase::AwaitingProposalResult);
    }

    #[test]
    fn a_stale_proposal_result_is_ignored() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        emitted(driver.decide(&cycle_input("")));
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
            driver.decide(&artifact_event(sequence, content));
        }
        emitted(driver.decide(&message(
            r#"{"kind":"MODEL_EVENT","payload":{"requestId":"r1","sequence":5,"type":"completed"}}"#,
        )));
        assert_eq!(
            driver.decide(&message(
                r#"{"kind":"PROPOSAL_RESULT","payload":{"proposalId":"stale","decision":"GRANTED"}}"#
            )),
            ConnectionDecision::AwaitSupervisor
        );
        assert_eq!(driver.phase(), WorkerPhase::AwaitingProposalResult);
    }

    #[test]
    fn reasoning_deltas_produce_no_message() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        emitted(driver.decide(&cycle_input("")));
        assert_eq!(
            driver.decide(&message(
                r#"{"kind":"MODEL_EVENT","payload":{"requestId":"r1","sequence":1,"type":"reasoning_delta","content":"SECRET"}}"#,
            )),
            ConnectionDecision::AwaitSupervisor
        );
    }

    #[test]
    fn an_unanchored_mutation_terminates_instead_of_emitting() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        emitted(driver.decide(&cycle_input("")));
        for (sequence, content) in [
            (
                1,
                r#"{"kind":"strategy","strategy":"edit","rationale":"evidence"}"#,
            ),
            (
                2,
                r#"{"kind":"evidence","evidenceId":"ev-1","summary":"shown"}"#,
            ),
            (3, r#"{"kind":"confidence","value":0.9}"#),
            (
                4,
                r#"{"kind":"action","actionKind":"mutation","capabilityId":"edit_file","arguments":[],"targetFrontierItemId":"frontier-1"}"#,
            ),
        ] {
            driver.decide(&artifact_event(sequence, content));
        }
        let decision = driver.decide(&message(
            r#"{"kind":"MODEL_EVENT","payload":{"requestId":"r1","sequence":5,"type":"completed"}}"#,
        ));
        assert_eq!(
            terminated(decision),
            ("MISSING_MOTIVATING_EVIDENCE".to_owned(), 1)
        );
    }

    #[test]
    fn an_out_of_order_cycle_input_terminates() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        emitted(driver.decide(&cycle_input("")));
        let (reason, _) = terminated(driver.decide(&cycle_input("")));
        assert!(reason.starts_with("AWAITING_MODEL_EVENTS_OUT_OF_ORDER"));
    }

    #[test]
    fn cancel_acknowledges_and_resets_the_cycle() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        emitted(driver.decide(&cycle_input("")));
        let outbound = emitted(driver.decide(&message(
            r#"{"kind":"CANCEL","payload":{"correlationId":"corr-1"}}"#,
        )));
        assert_eq!(
            outbound,
            vec![WorkerOutbound::CancelAck {
                correlation_id: Some("corr-1".to_owned())
            }]
        );
        assert_eq!(driver.phase(), WorkerPhase::AwaitingCycleInput);
    }

    #[test]
    fn control_messages_terminate_or_suspend_deterministically() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        assert!(matches!(
            driver.decide(&message(r#"{"kind":"PAUSE"}"#)),
            ConnectionDecision::AwaitSupervisor
        ));
        assert!(driver.is_suspended());
        assert!(matches!(
            driver.decide(&message(r#"{"kind":"RESUME"}"#)),
            ConnectionDecision::AwaitSupervisor
        ));
        assert!(!driver.is_suspended());

        for (kind, expected) in [
            ("CLOSE", "CLOSE"),
            ("FENCE", "FENCE"),
            ("REPLACE", "REPLACE"),
        ] {
            let (reason, _) =
                terminated(driver.decide(&message(&format!(r#"{{"kind":"{kind}"}}"#))));
            assert_eq!(reason, expected);
        }
    }
}
