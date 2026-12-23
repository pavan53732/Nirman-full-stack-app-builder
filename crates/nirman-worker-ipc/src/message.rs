//! JSON message envelopes carried in frames.
//!
//! Every worker-originated message carries the lease ID and attempt ID, as
//! TA §57.11 requires, so the envelope holds them once rather than each
//! payload repeating them. Payload bodies are JSON; the handshake, heartbeat,
//! cancellation acknowledgement, and exit bodies are typed here because the
//! connection itself needs them. Reasoning payload bodies land with the
//! reasoning engine.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::connection::{CAPS_VERSION, HANDSHAKE_VERSION, ensure_caps_version};
use crate::error::WorkerIpcError;
use crate::frame::{Channel, Frame};
use crate::kind::{SupervisorToWorkerKind, WorkerToSupervisorKind};
use crate::token::LaunchToken;

/// The `HELLO` payload: the identity and limits the handshake binds.
///
/// `leaseId` and `attemptId` travel in the [`WorkerMessage`] envelope that
/// carries this payload, so a `HELLO` message as a whole presents every field
/// TA §57.11 lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    /// The handshake protocol version.
    pub handshake_version: u32,
    /// The capability-declaration version the worker speaks.
    ///
    /// A peer that omits the field defaults to `0`, which
    /// [`Hello::validate_caps_version`] rejects as a typed mismatch rather
    /// than a payload error.
    #[serde(default)]
    pub caps_version: u32,
    /// The worker identity.
    pub worker_id: String,
    /// The worker role.
    pub role: String,
    /// The declared execution profile.
    pub execution_profile: String,
    /// The model profile the supervisor resolves for this worker.
    pub model_profile_id: String,
    /// The physical limits enforced by the Job Object.
    pub limits: crate::token::WorkerLimits,
    /// The per-launch nonce the launch token carried, echoed as hex.
    ///
    /// The supervisor retains only a digest of the launch binding, so the
    /// nonce is the one value that lets it re-derive that digest from the
    /// handshake. An older worker omits the field; an absent nonce is valid and
    /// binds nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_nonce: Option<String>,
}

impl Hello {
    /// Build the handshake payload from a launch token.
    pub fn from_token(token: &LaunchToken) -> Self {
        Self {
            handshake_version: HANDSHAKE_VERSION,
            caps_version: CAPS_VERSION,
            worker_id: token.worker_id.clone(),
            role: token.role.clone(),
            execution_profile: token.execution_profile.clone(),
            model_profile_id: token.model_profile_id.clone(),
            limits: token.limits,
            launch_nonce: token.launch_nonce.clone(),
        }
    }

    /// Validate the `capsVersion` this handshake presented.
    pub fn validate_caps_version(&self) -> Result<(), WorkerIpcError> {
        ensure_caps_version(self.caps_version)
    }

    /// The echoed launch nonce as bytes, or `None` when the worker presented
    /// none.
    ///
    /// A present nonce that is not the canonical 16-byte hex encoding is a
    /// typed [`WorkerIpcError::InvalidLaunchNonce`], so a malformed echo is
    /// rejected before it can be compared with a retained digest.
    pub fn launch_nonce_bytes(
        &self,
    ) -> Result<Option<[u8; crate::token::LAUNCH_NONCE_LEN]>, WorkerIpcError> {
        self.launch_nonce
            .as_deref()
            .map(crate::token::decode_launch_nonce)
            .transpose()
    }
}

/// The `HEARTBEAT` payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Heartbeat {
    /// Monotonic heartbeat sequence within the connection.
    pub sequence: u64,
    /// The highest durable sequence the worker has observed applied.
    pub last_ack_applied_sequence: u64,
}

/// The `CANCEL_ACK` payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelAck {
    /// The correlation of the `CANCEL` being acknowledged, when it carried one.
    pub correlation_id: Option<String>,
}

/// Why a lease was fenced (TA §57.11; ADR-263 P3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FenceReason {
    /// The supervisor is preempting this worker.
    Preemption,
}

/// The `FENCE` payload (TA §57.11; ADR-263 P3).
///
/// `PREEMPT` is not a wire kind: `SupervisorPreemptionProtocol` emits `FENCE`
/// with `fenceReason=PREEMPTION`, the target `leaseId` and `attemptId`, and the
/// cancellation watermark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fence {
    /// Why the lease is being fenced.
    pub fence_reason: FenceReason,
    /// The lease being fenced.
    pub lease_id: String,
    /// The attempt being fenced.
    pub attempt_id: String,
    /// The cancellation watermark the worker must not act behind.
    ///
    /// The corpus fixes the field, not its numeric encoding; this build
    /// carries it as a durable sequence.
    pub cancellation_watermark: u64,
}

/// The `EXIT` payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exit {
    /// Why the worker is leaving.
    pub reason: String,
    /// The process exit code the worker will use.
    pub exit_code: i32,
}

/// One worker-to-supervisor message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerMessage {
    /// The lease every worker-originated message carries.
    pub lease_id: String,
    /// The attempt every worker-originated message carries.
    pub attempt_id: String,
    /// The message kind.
    pub kind: WorkerToSupervisorKind,
    /// The kind-specific payload.
    #[serde(default)]
    pub payload: Value,
}

impl WorkerMessage {
    /// Build a message with a JSON `null` payload.
    pub fn new(
        kind: WorkerToSupervisorKind,
        lease_id: impl Into<String>,
        attempt_id: impl Into<String>,
    ) -> Self {
        Self {
            lease_id: lease_id.into(),
            attempt_id: attempt_id.into(),
            kind,
            payload: Value::Null,
        }
    }

    /// Build a message with a typed payload.
    pub fn with_payload<T: Serialize>(
        kind: WorkerToSupervisorKind,
        lease_id: impl Into<String>,
        attempt_id: impl Into<String>,
        payload: &T,
    ) -> Result<Self, WorkerIpcError> {
        Ok(Self {
            lease_id: lease_id.into(),
            attempt_id: attempt_id.into(),
            kind,
            payload: serde_json::to_value(payload)?,
        })
    }

    /// Build the `HELLO` handshake message for a launch token.
    pub fn hello(token: &LaunchToken) -> Result<Self, WorkerIpcError> {
        Self::with_payload(
            WorkerToSupervisorKind::Hello,
            &token.lease_id,
            &token.attempt_id,
            &Hello::from_token(token),
        )
    }

    /// Build a `HEARTBEAT` message.
    pub fn heartbeat(
        lease_id: impl Into<String>,
        attempt_id: impl Into<String>,
        sequence: u64,
        last_ack_applied_sequence: u64,
    ) -> Self {
        Self {
            lease_id: lease_id.into(),
            attempt_id: attempt_id.into(),
            kind: WorkerToSupervisorKind::Heartbeat,
            payload: serde_json::json!(Heartbeat {
                sequence,
                last_ack_applied_sequence,
            }),
        }
    }

    /// Build the `CANCEL_ACK` message answering a `CANCEL`.
    pub fn cancel_ack(
        lease_id: impl Into<String>,
        attempt_id: impl Into<String>,
        correlation_id: Option<String>,
    ) -> Self {
        Self {
            lease_id: lease_id.into(),
            attempt_id: attempt_id.into(),
            kind: WorkerToSupervisorKind::CancelAck,
            payload: serde_json::json!(CancelAck { correlation_id }),
        }
    }

    /// Build the `EXIT` message.
    pub fn exit(
        lease_id: impl Into<String>,
        attempt_id: impl Into<String>,
        reason: impl Into<String>,
        exit_code: i32,
    ) -> Self {
        Self {
            lease_id: lease_id.into(),
            attempt_id: attempt_id.into(),
            kind: WorkerToSupervisorKind::Exit,
            payload: serde_json::json!(Exit {
                reason: reason.into(),
                exit_code,
            }),
        }
    }

    /// Serialize the message to payload bytes.
    pub fn encode(&self) -> Result<Vec<u8>, WorkerIpcError> {
        Ok(serde_json::to_vec(self)?)
    }

    /// Deserialize a message from payload bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, WorkerIpcError> {
        Ok(serde_json::from_slice(bytes)?)
    }

    /// Wrap the message in a frame on its kind's lane.
    pub fn to_frame(&self) -> Result<Frame, WorkerIpcError> {
        Frame::new(self.kind.lane(), self.encode()?)
    }

    /// Unwrap a frame, rejecting a message on the wrong lane.
    pub fn from_frame(frame: Frame) -> Result<Self, WorkerIpcError> {
        let message = Self::decode(frame.payload())?;
        ensure_lane(message.kind.as_str(), message.kind.lane(), frame.channel())?;
        Ok(message)
    }
}

/// One supervisor-to-worker message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SupervisorMessage {
    /// The message kind.
    pub kind: SupervisorToWorkerKind,
    /// The kind-specific payload.
    #[serde(default)]
    pub payload: Value,
}

impl SupervisorMessage {
    /// Build a message with a JSON `null` payload.
    pub fn new(kind: SupervisorToWorkerKind) -> Self {
        Self {
            kind,
            payload: Value::Null,
        }
    }

    /// Build a message with a typed payload.
    pub fn with_payload<T: Serialize>(
        kind: SupervisorToWorkerKind,
        payload: &T,
    ) -> Result<Self, WorkerIpcError> {
        Ok(Self {
            kind,
            payload: serde_json::to_value(payload)?,
        })
    }

    /// Build the `FENCE` message the preemption protocol emits.
    ///
    /// TA §57.11: `PREEMPT` is not a wire kind; preemption is a `FENCE` with
    /// `fenceReason=PREEMPTION` and the target lease, attempt, and
    /// cancellation watermark.
    pub fn fence(
        lease_id: impl Into<String>,
        attempt_id: impl Into<String>,
        cancellation_watermark: u64,
    ) -> Self {
        Self {
            kind: SupervisorToWorkerKind::Fence,
            payload: serde_json::json!(Fence {
                fence_reason: FenceReason::Preemption,
                lease_id: lease_id.into(),
                attempt_id: attempt_id.into(),
                cancellation_watermark,
            }),
        }
    }

    /// The correlation ID a control message carries, when present.
    pub fn correlation_id(&self) -> Option<String> {
        self.payload
            .get("correlationId")
            .and_then(Value::as_str)
            .map(str::to_owned)
    }

    /// Serialize the message to payload bytes.
    pub fn encode(&self) -> Result<Vec<u8>, WorkerIpcError> {
        Ok(serde_json::to_vec(self)?)
    }

    /// Deserialize a message from payload bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, WorkerIpcError> {
        Ok(serde_json::from_slice(bytes)?)
    }

    /// Wrap the message in a frame on its kind's lane.
    pub fn to_frame(&self) -> Result<Frame, WorkerIpcError> {
        Frame::new(self.kind.lane(), self.encode()?)
    }

    /// Unwrap a frame, rejecting a message on the wrong lane.
    pub fn from_frame(frame: Frame) -> Result<Self, WorkerIpcError> {
        let message = Self::decode(frame.payload())?;
        ensure_lane(message.kind.as_str(), message.kind.lane(), frame.channel())?;
        Ok(message)
    }
}

/// Reject a message whose kind does not belong on the frame's channel.
fn ensure_lane(
    kind: &'static str,
    expected: Channel,
    actual: Channel,
) -> Result<(), WorkerIpcError> {
    if expected == actual {
        Ok(())
    } else {
        Err(WorkerIpcError::LaneMismatch {
            kind,
            channel: actual,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::token::{LaunchToken, WorkerLimits};

    fn token() -> LaunchToken {
        LaunchToken {
            pipe_path: "lease-pipe".to_owned(),
            worker_id: "worker-1".to_owned(),
            lease_id: "lease-1".to_owned(),
            attempt_id: "attempt-1".to_owned(),
            role: "UI_WORKER".to_owned(),
            execution_profile: "workspace-write".to_owned(),
            model_profile_id: "profile-a".to_owned(),
            limits: WorkerLimits::default(),
            launch_nonce: None,
        }
    }

    #[test]
    fn hello_carries_every_handshake_field() {
        let message = WorkerMessage::hello(&token()).expect("hello");
        assert_eq!(message.kind, WorkerToSupervisorKind::Hello);
        assert_eq!(message.lease_id, "lease-1");
        assert_eq!(message.attempt_id, "attempt-1");
        let hello: Hello = serde_json::from_value(message.payload.clone()).expect("payload");
        assert_eq!(hello.handshake_version, HANDSHAKE_VERSION);
        assert_eq!(hello.caps_version, CAPS_VERSION);
        assert!(hello.validate_caps_version().is_ok());
        assert_eq!(hello.worker_id, "worker-1");
        assert_eq!(hello.role, "UI_WORKER");
        assert_eq!(hello.execution_profile, "workspace-write");
        assert_eq!(hello.model_profile_id, "profile-a");
        assert_eq!(hello.limits, WorkerLimits::default());
        assert_eq!(hello.launch_nonce, None);
    }

    #[test]
    fn hello_echoes_the_launch_nonce() {
        let nonce = [0x5au8; 16];
        let text = crate::token::encode_launch_nonce(&nonce);
        let mut token = token();
        token.launch_nonce = Some(text.clone());

        let message = WorkerMessage::hello(&token).expect("hello");
        let hello: Hello = serde_json::from_value(message.payload.clone()).expect("payload");
        assert_eq!(hello.launch_nonce.as_deref(), Some(text.as_str()));
        assert_eq!(hello.launch_nonce_bytes().expect("bytes"), Some(nonce));

        // The echo survives the frame round trip the worker actually uses.
        let frame = message.to_frame().expect("frame");
        let decoded = WorkerMessage::from_frame(frame).expect("decode");
        let hello: Hello = serde_json::from_value(decoded.payload).expect("payload");
        assert_eq!(hello.launch_nonce_bytes().expect("bytes"), Some(nonce));
    }

    #[test]
    fn an_absent_launch_nonce_defaults_to_none() {
        let hello = Hello::from_token(&token());
        assert_eq!(hello.launch_nonce, None);
        assert_eq!(hello.launch_nonce_bytes().expect("bytes"), None);
        // Serialization omits the field, so an older supervisor reads the same
        // handshake.
        let value = serde_json::to_value(&hello).expect("json");
        assert!(value.get("launchNonce").is_none());
        let back: Hello = serde_json::from_value(value).expect("round trip");
        assert_eq!(back.launch_nonce, None);
    }

    #[test]
    fn hello_rejects_a_malformed_launch_nonce() {
        let mut hello = Hello::from_token(&token());
        hello.launch_nonce = Some("not-a-nonce".to_owned());
        assert!(matches!(
            hello.launch_nonce_bytes(),
            Err(WorkerIpcError::InvalidLaunchNonce(_))
        ));
    }

    #[test]
    fn worker_message_round_trips_through_a_frame() {
        let message = WorkerMessage::heartbeat("lease-1", "attempt-1", 3, 2);
        let frame = message.to_frame().expect("frame");
        assert_eq!(frame.channel(), Channel::Control);
        let decoded = WorkerMessage::from_frame(frame).expect("decode");
        assert_eq!(decoded, message);
        let heartbeat: Heartbeat = serde_json::from_value(decoded.payload).expect("payload");
        assert_eq!(heartbeat.sequence, 3);
        assert_eq!(heartbeat.last_ack_applied_sequence, 2);
    }

    #[test]
    fn supervisor_message_round_trips_through_a_frame() {
        let message = SupervisorMessage::with_payload(
            SupervisorToWorkerKind::Cancel,
            &serde_json::json!({ "correlationId": "corr-9" }),
        )
        .expect("message");
        let frame = message.to_frame().expect("frame");
        assert_eq!(frame.channel(), Channel::Control);
        let decoded = SupervisorMessage::from_frame(frame).expect("decode");
        assert_eq!(decoded.kind, SupervisorToWorkerKind::Cancel);
        assert_eq!(decoded.correlation_id().as_deref(), Some("corr-9"));
    }

    #[test]
    fn a_bulk_kind_on_the_control_lane_is_rejected() {
        let message = WorkerMessage::new(WorkerToSupervisorKind::Proposal, "lease", "attempt");
        let frame = Frame::new(Channel::Control, message.encode().expect("encode")).expect("frame");
        assert!(matches!(
            WorkerMessage::from_frame(frame),
            Err(WorkerIpcError::LaneMismatch {
                kind: "PROPOSAL",
                ..
            })
        ));
    }

    #[test]
    fn a_control_kind_on_the_bulk_lane_is_rejected() {
        let message = SupervisorMessage::new(SupervisorToWorkerKind::Close);
        let frame = Frame::new(Channel::Bulk, message.encode().expect("encode")).expect("frame");
        assert!(matches!(
            SupervisorMessage::from_frame(frame),
            Err(WorkerIpcError::LaneMismatch { kind: "CLOSE", .. })
        ));
    }

    #[test]
    fn hello_exchanges_caps_version() {
        let hello = Hello::from_token(&token());
        let value = serde_json::to_value(&hello).expect("json");
        assert_eq!(value["capsVersion"], serde_json::json!(CAPS_VERSION));
        assert_eq!(
            serde_json::from_value::<Hello>(value).expect("round trip"),
            hello
        );
    }

    #[test]
    fn hello_rejects_a_mismatched_or_missing_caps_version() {
        let mut hello = Hello::from_token(&token());
        hello.caps_version = CAPS_VERSION + 1;
        assert!(matches!(
            hello.validate_caps_version(),
            Err(WorkerIpcError::CapsVersionMismatch { .. })
        ));

        // A peer that omits capsVersion deserializes (default 0) and is then
        // rejected as a typed mismatch, not a payload error.
        let mut value = serde_json::to_value(Hello::from_token(&token())).expect("json");
        value.as_object_mut().expect("object").remove("capsVersion");
        let hello: Hello = serde_json::from_value(value).expect("default");
        assert_eq!(hello.caps_version, 0);
        assert!(matches!(
            hello.validate_caps_version(),
            Err(WorkerIpcError::CapsVersionMismatch { received: 0, .. })
        ));
    }

    #[test]
    fn preemption_is_a_fence_with_the_canonical_payload() {
        let message = SupervisorMessage::fence("lease-1", "attempt-2", 41);
        assert_eq!(message.kind, SupervisorToWorkerKind::Fence);
        assert_eq!(message.kind.lane(), Channel::Control);

        let fence: Fence = serde_json::from_value(message.payload.clone()).expect("payload");
        assert_eq!(fence.fence_reason, FenceReason::Preemption);
        assert_eq!(fence.lease_id, "lease-1");
        assert_eq!(fence.attempt_id, "attempt-2");
        assert_eq!(fence.cancellation_watermark, 41);

        let value = serde_json::to_value(&fence).expect("json");
        assert_eq!(value["fenceReason"], serde_json::json!("PREEMPTION"));
        assert_eq!(value["leaseId"], serde_json::json!("lease-1"));
        assert_eq!(value["attemptId"], serde_json::json!("attempt-2"));
        assert_eq!(value["cancellationWatermark"], serde_json::json!(41));

        // It survives the framed round trip on the control lane.
        let frame = message.to_frame().expect("frame");
        let decoded = SupervisorMessage::from_frame(frame).expect("decode");
        let fence: Fence = serde_json::from_value(decoded.payload).expect("payload");
        assert_eq!(fence.fence_reason, FenceReason::Preemption);
    }

    #[test]
    fn cancel_ack_and_exit_payloads_are_typed() {
        let ack = WorkerMessage::cancel_ack("lease", "attempt", Some("corr-1".to_owned()));
        let ack_payload: CancelAck = serde_json::from_value(ack.payload).expect("ack");
        assert_eq!(ack_payload.correlation_id.as_deref(), Some("corr-1"));

        let exit = WorkerMessage::exit("lease", "attempt", "CLOSE", 0);
        let exit_payload: Exit = serde_json::from_value(exit.payload).expect("exit");
        assert_eq!(exit_payload.reason, "CLOSE");
        assert_eq!(exit_payload.exit_code, 0);
    }
}
