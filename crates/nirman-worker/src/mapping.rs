//! Serialization of the connection driver's typed outbound messages into
//! `WorkerMessage` envelopes (TA §57.11, §71.3).
//!
//! The driver in `nirman-agents` decides *what* to send as a
//! [`WorkerOutbound`]; this module is the serializer that owns the envelope
//! fields the connection requires on every message (the lease and attempt
//! identities) and renders the typed payload as JSON. It is a pure function of
//! its arguments, so the exact bytes a scripted supervisor sequence produces
//! are reproducible in a unit test.
//!
//! Only structured artifacts cross this boundary. A `ReasoningArtifact`
//! carries a strategy, its cited basis, confidence, and a declarative next
//! action; no model reasoning text exists in any payload this module can
//! produce.

use nirman_agents::artifact::ReasoningArtifact;
use nirman_agents::connection::WorkerOutbound;
use nirman_agents::model_call::ModelCall;
use nirman_agents::proposal::AgentProposal;
use nirman_worker_ipc::{WorkerIpcError, WorkerMessage, WorkerToSupervisorKind};
use serde_json::{Value, json};

/// Render one typed outbound message as the envelope the supervisor reads.
///
/// `EXIT` and `CANCEL_ACK` reuse the typed constructors of the protocol crate;
/// the reasoning kinds carry a JSON body built from the structured fields of
/// the artifact, proposal, model call, or capability query.
pub(crate) fn to_worker_message(
    lease_id: &str,
    attempt_id: &str,
    outbound: &WorkerOutbound,
) -> Result<WorkerMessage, WorkerIpcError> {
    match outbound {
        WorkerOutbound::ModelCall(call) => WorkerMessage::with_payload(
            WorkerToSupervisorKind::ModelCall,
            lease_id,
            attempt_id,
            &model_call_payload(call),
        ),
        WorkerOutbound::Proposal(proposal) => WorkerMessage::with_payload(
            WorkerToSupervisorKind::Proposal,
            lease_id,
            attempt_id,
            &proposal_payload(proposal),
        ),
        WorkerOutbound::ReasoningArtifact(artifact) => WorkerMessage::with_payload(
            WorkerToSupervisorKind::ReasoningArtifact,
            lease_id,
            attempt_id,
            &artifact_payload(artifact),
        ),
        WorkerOutbound::CapabilityQuery(query) => WorkerMessage::with_payload(
            WorkerToSupervisorKind::CapabilityQuery,
            lease_id,
            attempt_id,
            &json!({ "requested": query.requested }),
        ),
        WorkerOutbound::CancelAck { correlation_id } => Ok(WorkerMessage::cancel_ack(
            lease_id,
            attempt_id,
            correlation_id.clone(),
        )),
        WorkerOutbound::Exit { reason, exit_code } => Ok(WorkerMessage::exit(
            lease_id,
            attempt_id,
            reason.clone(),
            *exit_code,
        )),
    }
}

/// The `MODEL_CALL` body: the purpose and every context item by reference.
fn model_call_payload(call: &ModelCall) -> Value {
    json!({
        "purpose": call.purpose.as_str(),
        "contextItems": call
            .context_items
            .iter()
            .map(|item| json!({ "kind": item.kind(), "reference": item.reference() }))
            .collect::<Vec<_>>(),
        "hypotheses": call
            .hypotheses
            .iter()
            .map(|hypothesis| {
                json!({
                    "hypothesisId": hypothesis.hypothesis_id,
                    "statement": hypothesis.statement,
                })
            })
            .collect::<Vec<_>>(),
        "rejectedStrategies": call
            .rejected_strategies
            .iter()
            .map(|strategy| {
                json!({
                    "strategy": strategy.strategy,
                    "rejectionReason": strategy.rejection_reason,
                    "failureSignatureId": strategy.failure_signature_id,
                })
            })
            .collect::<Vec<_>>(),
        "effortGrant": call.effort_grant.as_ref().map(|grant| {
            json!({
                "grantId": grant.grant_id,
                "effortLevel": grant.effort_level.as_str(),
            })
        }),
        "pendingEvidenceTriggers": call
            .pending_evidence_triggers
            .iter()
            .map(|trigger| trigger.trigger_id.clone())
            .collect::<Vec<_>>(),
    })
}

/// The `PROPOSAL` body.
///
/// The four authority-owned status fields are deliberately absent: the worker
/// cannot fill them, and the supervisor's kernel sets them when it decides.
fn proposal_payload(proposal: &AgentProposal) -> Value {
    json!({
        "proposalId": proposal.proposal_id,
        "sourceProvider": proposal.source_provider,
        "sourceWorker": proposal.source_worker,
        "inputRevision": proposal.input_revision,
        "actionType": {
            "kind": proposal.action_type.kind.as_str(),
            "capabilityId": proposal.action_type.capability_id,
        },
        "actionArguments": proposal
            .action_arguments
            .iter()
            .map(|argument| json!({ "name": argument.name, "value": argument.value }))
            .collect::<Vec<_>>(),
        "expectedObservation": proposal.expected_observation,
        "targetFrontierItemId": proposal.target_frontier_item_id,
        "motivatingEvidenceId": proposal.motivating_evidence_id,
        "requiredCapabilities": proposal.required_capabilities,
        "riskClass": proposal.risk_class,
    })
}

/// The `REASONING_ARTIFACT` body.
fn artifact_payload(artifact: &ReasoningArtifact) -> Value {
    json!({
        "artifactId": artifact.artifact_id,
        "cycleId": artifact.cycle_id,
        "taskId": artifact.task_id,
        "producedAtEventId": artifact.produced_at_event_id,
        "objective": artifact.objective,
        "assumptions": artifact.assumptions,
        "activeConstraints": artifact.active_constraints,
        "lockedDecisions": artifact.locked_decisions,
        "hypotheses": artifact.hypotheses,
        "alternativesConsidered": artifact
            .alternatives_considered
            .iter()
            .map(|alternative| {
                json!({
                    "strategy": alternative.strategy,
                    "rejectionReason": alternative.rejection_reason,
                })
            })
            .collect::<Vec<_>>(),
        "selectedStrategy": artifact.selected_strategy,
        "selectionBasis": artifact
            .selection_basis
            .iter()
            .map(|basis| json!({ "kind": basis.kind.as_str(), "reference": basis.reference }))
            .collect::<Vec<_>>(),
        "confidence": artifact.confidence,
        "uncertainties": artifact.uncertainties,
        "expectedEffect": artifact.expected_effect,
        "nextAction": artifact.next_action.as_ref().map(|action| {
            json!({
                "capabilityId": action.capability_id,
                "arguments": action
                    .arguments
                    .iter()
                    .map(|argument| json!({ "name": argument.name, "value": argument.value }))
                    .collect::<Vec<_>>(),
            })
        }),
        "requiredCapabilities": artifact.required_capabilities,
        "delegationPlan": artifact.delegation_plan,
        "validationPlan": artifact
            .validation_plan
            .iter()
            .map(|entry| {
                json!({
                    "method": entry.method,
                    "targetSurface": entry.target_surface,
                })
            })
            .collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use nirman_agents::connection::{ConnectionDecision, WorkerConnectionDriver};
    use nirman_worker_ipc::{SupervisorMessage, WorkerToSupervisorKind};

    use super::*;

    /// What one scripted supervisor exchange produced, already serialized.
    #[derive(Debug)]
    enum Mapped {
        Nothing,
        Messages(Vec<WorkerMessage>),
        Terminate(WorkerMessage),
    }

    fn serialize(outbound: &WorkerOutbound) -> WorkerMessage {
        to_worker_message("lease-1", "attempt-1", outbound).expect("serialize")
    }

    fn decide(driver: &mut WorkerConnectionDriver, payload: &str) -> Mapped {
        let message = SupervisorMessage::decode(payload.as_bytes()).expect("decode");
        match driver.decide(&message) {
            ConnectionDecision::AwaitSupervisor => Mapped::Nothing,
            ConnectionDecision::Emit(outbound) => {
                Mapped::Messages(outbound.iter().map(serialize).collect())
            }
            ConnectionDecision::Terminate(outbound) => Mapped::Terminate(serialize(&outbound)),
        }
    }

    fn messages(mapped: Mapped) -> Vec<WorkerMessage> {
        match mapped {
            Mapped::Messages(messages) => messages,
            other => panic!("expected messages, got {other:?}"),
        }
    }

    fn terminated(mapped: Mapped) -> WorkerMessage {
        match mapped {
            Mapped::Terminate(message) => message,
            other => panic!("expected termination, got {other:?}"),
        }
    }

    fn cycle_input(extra: &str) -> String {
        format!(
            r#"{{"kind":"CYCLE_INPUT","payload":{{"cycleId":"c1","taskId":"t1","goal":"g"{extra}}}}}"#
        )
    }

    fn model_event(sequence: u64, event_type: &str, content: &str) -> String {
        format!(
            r#"{{"kind":"MODEL_EVENT","payload":{{"requestId":"r1","sequence":{sequence},"type":"{event_type}","content":{content}}}}}"#
        )
    }

    fn completed(sequence: u64) -> String {
        format!(
            r#"{{"kind":"MODEL_EVENT","payload":{{"requestId":"r1","sequence":{sequence},"type":"completed"}}}}"#
        )
    }

    /// Feed the strategy, evidence, and confidence artifacts of a cycle.
    fn feed_cycle(driver: &mut WorkerConnectionDriver) {
        assert!(matches!(
            decide(driver, &cycle_input("")),
            Mapped::Messages(_)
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
        ] {
            assert!(matches!(
                decide(driver, &model_event(sequence, "started", content)),
                Mapped::Nothing
            ));
        }
    }

    #[test]
    fn a_cycle_input_is_serialized_as_a_model_call_with_references() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        let messages = messages(decide(
            &mut driver,
            &cycle_input(
                r#","taskContext":[{"kind":"file","reference":"src/main.kt"}],"hypotheses":[{"hypothesisId":"h-1","statement":"s"}],"requiredCapabilities":[]"#,
            ),
        ));
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].kind, WorkerToSupervisorKind::ModelCall);
        assert_eq!(messages[0].lease_id, "lease-1");
        assert_eq!(messages[0].attempt_id, "attempt-1");
        assert_eq!(messages[0].payload["purpose"], "STRATEGIZE");
        assert_eq!(messages[0].payload["contextItems"][0]["kind"], "file");
        assert_eq!(
            messages[0].payload["contextItems"][0]["reference"],
            "src/main.kt"
        );
        assert_eq!(messages[0].payload["hypotheses"][0]["hypothesisId"], "h-1");
    }

    #[test]
    fn an_unknown_capability_is_serialized_as_a_capability_query() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        let messages = messages(decide(
            &mut driver,
            &cycle_input(r#","requiredCapabilities":["read_file"]"#),
        ));
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].kind, WorkerToSupervisorKind::CapabilityQuery);
        assert_eq!(messages[0].payload["requested"][0], "read_file");
    }

    #[test]
    fn a_completed_cycle_serializes_the_artifact_then_the_proposal() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        feed_cycle(&mut driver);
        for (sequence, content) in [
            (
                4,
                r#"{"kind":"expected_effect","statement":"the test passes"}"#,
            ),
            (
                5,
                r#"{"kind":"action","actionKind":"observation","capabilityId":"read_file","arguments":[{"name":"path","value":"src/main.kt"}]}"#,
            ),
        ] {
            assert!(matches!(
                decide(&mut driver, &model_event(sequence, "started", content)),
                Mapped::Nothing
            ));
        }

        let messages = messages(decide(&mut driver, &completed(6)));
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].kind, WorkerToSupervisorKind::ReasoningArtifact);
        assert_eq!(messages[0].payload["selectedStrategy"], "patch");
        assert_eq!(messages[0].payload["selectionBasis"][0]["kind"], "evidence");
        assert_eq!(
            messages[0].payload["selectionBasis"][0]["reference"],
            "ev-1"
        );
        assert_eq!(
            messages[0].payload["nextAction"]["capabilityId"],
            "read_file"
        );

        assert_eq!(messages[1].kind, WorkerToSupervisorKind::Proposal);
        assert_eq!(messages[1].payload["actionType"]["kind"], "observation");
        assert_eq!(
            messages[1].payload["actionType"]["capabilityId"],
            "read_file"
        );
        assert_eq!(messages[1].payload["actionArguments"][0]["name"], "path");
        // The worker never fills an authority-owned status field.
        assert!(messages[1].payload.get("policyStatus").is_none());
        assert!(messages[1].payload.get("transactionStatus").is_none());
    }

    #[test]
    fn an_unanchored_mutation_is_rejected_before_any_proposal_is_serialized() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        assert!(matches!(
            decide(&mut driver, &cycle_input("")),
            Mapped::Messages(_)
        ));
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
            assert!(matches!(
                decide(&mut driver, &model_event(sequence, "started", content)),
                Mapped::Nothing
            ));
        }
        let exit = terminated(decide(&mut driver, &completed(5)));
        assert_eq!(exit.kind, WorkerToSupervisorKind::Exit);
        assert_eq!(exit.payload["reason"], "MISSING_MOTIVATING_EVIDENCE");
        assert_eq!(exit.payload["exitCode"], 1);
    }

    #[test]
    fn a_terminating_decision_serializes_the_canonical_outcome_token() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        let exit = terminated(decide(
            &mut driver,
            r#"{"kind":"DECISION","payload":{"decision":"terminate"}}"#,
        ));
        assert_eq!(exit.kind, WorkerToSupervisorKind::Exit);
        assert_eq!(exit.payload["reason"], "DECISION_TERMINATE");
        assert_eq!(exit.payload["exitCode"], 0);
    }

    #[test]
    fn a_cancel_is_acknowledged_with_its_correlation() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        let messages = messages(decide(
            &mut driver,
            r#"{"kind":"CANCEL","payload":{"correlationId":"corr-1"}}"#,
        ));
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].kind, WorkerToSupervisorKind::CancelAck);
        assert_eq!(messages[0].payload["correlationId"], "corr-1");
    }

    #[test]
    fn close_fence_and_replace_serialize_as_exit() {
        for (kind, reason) in [
            ("CLOSE", "CLOSE"),
            ("FENCE", "FENCE"),
            ("REPLACE", "REPLACE"),
        ] {
            let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
            let exit = terminated(decide(&mut driver, &format!(r#"{{"kind":"{kind}"}}"#)));
            assert_eq!(exit.kind, WorkerToSupervisorKind::Exit);
            assert_eq!(exit.payload["reason"], reason);
        }
    }

    #[test]
    fn a_reasoning_delta_serializes_to_nothing() {
        let mut driver = WorkerConnectionDriver::new("lease-1", "attempt-1");
        assert!(matches!(
            decide(&mut driver, &cycle_input("")),
            Mapped::Messages(_)
        ));
        assert!(matches!(
            decide(
                &mut driver,
                &model_event(1, "reasoning_delta", r#""SECRET""#),
            ),
            Mapped::Nothing
        ));
    }
}
