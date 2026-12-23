//! The message kinds of `WorkerConnection` and their lane assignment
//! (TA §57.11; `nirman-schemas.md` §2.90).
//!
//! The protocol has one kind enum per direction plus the canonical control
//! lane set. A kind's lane is a property of the kind: the eleven control kinds
//! travel on channel `0x00`, every other kind on channel `0x01` (bulk). This is
//! the smallest rule consistent with the architecture, which names the bulk
//! kinds `REASONING_ARTIFACT`, `MODEL_CALL`, `PROPOSAL`, and
//! `DELIBERATION_RECORD` and assigns the rest of the control set explicitly;
//! the handshake and result kinds are therefore bulk.

use serde::{Deserialize, Serialize};

use crate::frame::Channel;

/// Worker-to-supervisor message kinds (TA §57.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WorkerToSupervisorKind {
    /// Opens the connection with the handshake identity.
    Hello,
    /// Proves the worker process is alive.
    Heartbeat,
    /// Requests a model call through the supervisor's `ModelGateway`.
    ModelCall,
    /// Submits an `AgentProposal` for authorization.
    Proposal,
    /// Asks what the worker's capability ceiling admits.
    CapabilityQuery,
    /// Reports a `ReasoningArtifact` for durable commitment.
    ReasoningArtifact,
    /// Reports a `DeliberationRecord` for durable commitment.
    DeliberationRecord,
    /// Acknowledges a supervisor `CANCEL`.
    CancelAck,
    /// Ends the worker's participation in the connection.
    Exit,
}

impl WorkerToSupervisorKind {
    /// Every worker-to-supervisor kind, in schema order.
    pub const ALL: [Self; 9] = [
        Self::Hello,
        Self::Heartbeat,
        Self::ModelCall,
        Self::Proposal,
        Self::CapabilityQuery,
        Self::ReasoningArtifact,
        Self::DeliberationRecord,
        Self::CancelAck,
        Self::Exit,
    ];

    /// The canonical wire token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hello => "HELLO",
            Self::Heartbeat => "HEARTBEAT",
            Self::ModelCall => "MODEL_CALL",
            Self::Proposal => "PROPOSAL",
            Self::CapabilityQuery => "CAPABILITY_QUERY",
            Self::ReasoningArtifact => "REASONING_ARTIFACT",
            Self::DeliberationRecord => "DELIBERATION_RECORD",
            Self::CancelAck => "CANCEL_ACK",
            Self::Exit => "EXIT",
        }
    }

    /// The lane this kind travels on.
    pub fn lane(self) -> Channel {
        match self {
            Self::Heartbeat | Self::CancelAck => Channel::Control,
            Self::Hello
            | Self::ModelCall
            | Self::Proposal
            | Self::CapabilityQuery
            | Self::ReasoningArtifact
            | Self::DeliberationRecord
            | Self::Exit => Channel::Bulk,
        }
    }
}

/// Supervisor-to-worker message kinds (TA §57.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SupervisorToWorkerKind {
    /// Accepts the handshake.
    Welcome,
    /// Delivers the next reasoning-cycle input.
    CycleInput,
    /// Streams a normalized model event.
    ModelEvent,
    /// Returns the outcome of a proposal.
    ProposalResult,
    /// Answers a capability query.
    CapabilityAnswer,
    /// Carries a decision the worker must honor.
    Decision,
    /// Suspends work.
    Pause,
    /// Resumes work.
    Resume,
    /// Requests cancellation; the worker answers with `CANCEL_ACK`.
    Cancel,
    /// Ends the connection.
    Close,
    /// Fences the lease; the worker can no longer act under it.
    Fence,
    /// Replaces this worker incarnation.
    Replace,
    /// The plan the worker holds has been superseded.
    PlanSuperseded,
    /// Requests reconciliation of the worker's view with durable state.
    Reconcile,
    /// Requests recovery after an interruption.
    Recover,
}

impl SupervisorToWorkerKind {
    /// Every supervisor-to-worker kind, in schema order.
    pub const ALL: [Self; 15] = [
        Self::Welcome,
        Self::CycleInput,
        Self::ModelEvent,
        Self::ProposalResult,
        Self::CapabilityAnswer,
        Self::Decision,
        Self::Pause,
        Self::Resume,
        Self::Cancel,
        Self::Close,
        Self::Fence,
        Self::Replace,
        Self::PlanSuperseded,
        Self::Reconcile,
        Self::Recover,
    ];

    /// The canonical wire token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Welcome => "WELCOME",
            Self::CycleInput => "CYCLE_INPUT",
            Self::ModelEvent => "MODEL_EVENT",
            Self::ProposalResult => "PROPOSAL_RESULT",
            Self::CapabilityAnswer => "CAPABILITY_ANSWER",
            Self::Decision => "DECISION",
            Self::Pause => "PAUSE",
            Self::Resume => "RESUME",
            Self::Cancel => "CANCEL",
            Self::Close => "CLOSE",
            Self::Fence => "FENCE",
            Self::Replace => "REPLACE",
            Self::PlanSuperseded => "PLAN_SUPERSEDED",
            Self::Reconcile => "RECONCILE",
            Self::Recover => "RECOVER",
        }
    }

    /// The lane this kind travels on.
    pub fn lane(self) -> Channel {
        match self {
            Self::Pause
            | Self::Resume
            | Self::Cancel
            | Self::Close
            | Self::Fence
            | Self::Replace
            | Self::PlanSuperseded
            | Self::Reconcile
            | Self::Recover => Channel::Control,
            Self::Welcome
            | Self::CycleInput
            | Self::ModelEvent
            | Self::ProposalResult
            | Self::CapabilityAnswer
            | Self::Decision => Channel::Bulk,
        }
    }
}

/// The one direction a control-lane kind travels (TA §57.11; ADR-263 P3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControlDirection {
    /// The worker sends it to the supervisor.
    WorkerToSupervisor,
    /// The supervisor sends it to the worker.
    SupervisorToWorker,
}

/// The canonical contents of the reserved control lane (TA §57.11; schema
/// `WorkerConnection.controlMessageKinds`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ControlLaneKind {
    /// Worker liveness signal.
    Heartbeat,
    /// Supervisor cancellation request.
    Cancel,
    /// Worker acknowledgement of cancellation.
    CancelAck,
    /// Supervisor suspension.
    Pause,
    /// Supervisor resumption.
    Resume,
    /// Lease fencing.
    Fence,
    /// Worker replacement.
    Replace,
    /// Plan supersession.
    PlanSuperseded,
    /// View reconciliation request.
    Reconcile,
    /// Recovery request.
    Recover,
    /// Connection close.
    Close,
}

impl ControlLaneKind {
    /// The eleven canonical control kinds, in schema order.
    pub const ALL: [Self; 11] = [
        Self::Heartbeat,
        Self::Cancel,
        Self::CancelAck,
        Self::Pause,
        Self::Resume,
        Self::Fence,
        Self::Replace,
        Self::PlanSuperseded,
        Self::Reconcile,
        Self::Recover,
        Self::Close,
    ];

    /// The canonical wire token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Heartbeat => "HEARTBEAT",
            Self::Cancel => "CANCEL",
            Self::CancelAck => "CANCEL_ACK",
            Self::Pause => "PAUSE",
            Self::Resume => "RESUME",
            Self::Fence => "FENCE",
            Self::Replace => "REPLACE",
            Self::PlanSuperseded => "PLAN_SUPERSEDED",
            Self::Reconcile => "RECONCILE",
            Self::Recover => "RECOVER",
            Self::Close => "CLOSE",
        }
    }

    /// The one direction this control kind travels.
    ///
    /// TA §57.11: `CANCEL` is supervisor→worker and is acknowledged only by
    /// `CANCEL_ACK` worker→supervisor. Every other control kind is
    /// supervisor→worker except `HEARTBEAT` and `CANCEL_ACK`. No control kind
    /// is peer-to-peer.
    pub fn direction(self) -> ControlDirection {
        match self {
            Self::Heartbeat | Self::CancelAck => ControlDirection::WorkerToSupervisor,
            Self::Cancel
            | Self::Pause
            | Self::Resume
            | Self::Fence
            | Self::Replace
            | Self::PlanSuperseded
            | Self::Reconcile
            | Self::Recover
            | Self::Close => ControlDirection::SupervisorToWorker,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_kind_counts_and_tokens_match_the_schema() {
        assert_eq!(WorkerToSupervisorKind::ALL.len(), 9);
        let tokens: Vec<_> = WorkerToSupervisorKind::ALL
            .iter()
            .map(|kind| kind.as_str())
            .collect();
        assert_eq!(
            tokens,
            [
                "HELLO",
                "HEARTBEAT",
                "MODEL_CALL",
                "PROPOSAL",
                "CAPABILITY_QUERY",
                "REASONING_ARTIFACT",
                "DELIBERATION_RECORD",
                "CANCEL_ACK",
                "EXIT",
            ]
        );
    }

    #[test]
    fn supervisor_kind_counts_and_tokens_match_the_schema() {
        assert_eq!(SupervisorToWorkerKind::ALL.len(), 15);
        let tokens: Vec<_> = SupervisorToWorkerKind::ALL
            .iter()
            .map(|kind| kind.as_str())
            .collect();
        assert_eq!(
            tokens,
            [
                "WELCOME",
                "CYCLE_INPUT",
                "MODEL_EVENT",
                "PROPOSAL_RESULT",
                "CAPABILITY_ANSWER",
                "DECISION",
                "PAUSE",
                "RESUME",
                "CANCEL",
                "CLOSE",
                "FENCE",
                "REPLACE",
                "PLAN_SUPERSEDED",
                "RECONCILE",
                "RECOVER",
            ]
        );
    }

    #[test]
    fn control_lane_set_is_exactly_the_eleven_canonical_kinds() {
        assert_eq!(ControlLaneKind::ALL.len(), 11);
        let tokens: Vec<_> = ControlLaneKind::ALL
            .iter()
            .map(|kind| kind.as_str())
            .collect();
        assert_eq!(
            tokens,
            [
                "HEARTBEAT",
                "CANCEL",
                "CANCEL_ACK",
                "PAUSE",
                "RESUME",
                "FENCE",
                "REPLACE",
                "PLAN_SUPERSEDED",
                "RECONCILE",
                "RECOVER",
                "CLOSE",
            ]
        );
    }

    #[test]
    fn worker_kinds_are_assigned_to_the_expected_lanes() {
        for kind in WorkerToSupervisorKind::ALL {
            let expected = match kind {
                WorkerToSupervisorKind::Heartbeat | WorkerToSupervisorKind::CancelAck => {
                    Channel::Control
                }
                _ => Channel::Bulk,
            };
            assert_eq!(kind.lane(), expected, "{kind:?}");
        }
    }

    #[test]
    fn supervisor_kinds_are_assigned_to_the_expected_lanes() {
        for kind in SupervisorToWorkerKind::ALL {
            let expected = match kind {
                SupervisorToWorkerKind::Pause
                | SupervisorToWorkerKind::Resume
                | SupervisorToWorkerKind::Cancel
                | SupervisorToWorkerKind::Close
                | SupervisorToWorkerKind::Fence
                | SupervisorToWorkerKind::Replace
                | SupervisorToWorkerKind::PlanSuperseded
                | SupervisorToWorkerKind::Reconcile
                | SupervisorToWorkerKind::Recover => Channel::Control,
                _ => Channel::Bulk,
            };
            assert_eq!(kind.lane(), expected, "{kind:?}");
        }
    }

    #[test]
    fn every_control_lane_kind_is_a_kind_of_one_direction() {
        for control in ControlLaneKind::ALL {
            let token = control.as_str();
            let worker = WorkerToSupervisorKind::ALL
                .iter()
                .any(|kind| kind.as_str() == token);
            let supervisor = SupervisorToWorkerKind::ALL
                .iter()
                .any(|kind| kind.as_str() == token);
            assert!(
                worker ^ supervisor,
                "{token} must belong to exactly one direction"
            );
        }
    }

    #[test]
    fn every_control_kind_has_exactly_one_direction() {
        for control in ControlLaneKind::ALL {
            let token = control.as_str();
            let expected = if token == "HEARTBEAT" || token == "CANCEL_ACK" {
                ControlDirection::WorkerToSupervisor
            } else {
                ControlDirection::SupervisorToWorker
            };
            assert_eq!(control.direction(), expected, "{token}");

            // The direction agrees with the kind enum that carries the token.
            match control.direction() {
                ControlDirection::WorkerToSupervisor => assert!(
                    WorkerToSupervisorKind::ALL
                        .iter()
                        .any(|kind| kind.as_str() == token),
                    "{token} is not a worker-to-supervisor kind"
                ),
                ControlDirection::SupervisorToWorker => assert!(
                    SupervisorToWorkerKind::ALL
                        .iter()
                        .any(|kind| kind.as_str() == token),
                    "{token} is not a supervisor-to-worker kind"
                ),
            }
        }
        assert_eq!(
            ControlLaneKind::Cancel.direction(),
            ControlDirection::SupervisorToWorker
        );
        assert_eq!(
            ControlLaneKind::CancelAck.direction(),
            ControlDirection::WorkerToSupervisor
        );
    }

    #[test]
    fn kinds_serialize_as_screaming_snake_case() {
        assert_eq!(
            serde_json::to_string(&WorkerToSupervisorKind::ModelCall).expect("json"),
            "\"MODEL_CALL\""
        );
        assert_eq!(
            serde_json::to_string(&SupervisorToWorkerKind::PlanSuperseded).expect("json"),
            "\"PLAN_SUPERSEDED\""
        );
        let parsed: WorkerToSupervisorKind = serde_json::from_str("\"CANCEL_ACK\"").expect("parse");
        assert_eq!(parsed, WorkerToSupervisorKind::CancelAck);
    }
}
