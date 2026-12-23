//! `nirman-worker-ipc` — the `WorkerConnection` protocol (TA §57.11, §3.5):
//! launch-token handshake, heartbeat, framing, and the worker and supervisor
//! message kinds.
//!
//! A worker process reaches the supervisor through this connection only. It
//! holds no provider credential, no workspace handle, and no socket
//! (ADR-222).
//!
//! # Wire format
//!
//! Frames are `[4-byte big-endian uint32 payload_length][1-byte uint8
//! channel_id][payload_bytes]` with a 16 MiB payload maximum. Channel `0x00`
//! is the reserved control lane and channel `0x01` is the bulk lane. Payloads
//! are JSON message envelopes.
//!
//! # Launch token
//!
//! The supervisor writes a one-time launch token to the worker's standard
//! input, never argv or the environment. It names the per-lease pipe and binds
//! the handshake identity ([`LaunchToken`]).

#![deny(missing_docs)]

pub mod connection;
pub mod error;
pub mod frame;
pub mod kind;
pub mod lane;
pub mod message;
pub mod token;

pub use connection::{
    CAPS_VERSION, ConnectionIdentity, HANDSHAKE_VERSION, HEARTBEAT_INTERVAL_MS, ReconnectPolicy,
    STALE_THRESHOLD_MS, WorkerConnection, WorkerConnectionState, ensure_caps_version,
};
pub use error::WorkerIpcError;
pub use frame::{Channel, FRAME_HEADER_LEN, Frame, MAX_FRAME_SIZE};
pub use kind::{ControlDirection, ControlLaneKind, SupervisorToWorkerKind, WorkerToSupervisorKind};
pub use lane::{
    BULK_HIGH_WATER_BYTES, BULK_LOW_WATER_BYTES, CONTROL_LANE_CAPACITY, LanePressure, LanePush,
    LaneQueues,
};
pub use message::{
    CancelAck, Exit, Fence, FenceReason, Heartbeat, Hello, SupervisorMessage, WorkerMessage,
};
pub use token::{
    DEFAULT_WORKER_ACTIVE_PROCESS_LIMIT, DEFAULT_WORKER_MEMORY_LIMIT_BYTES, LAUNCH_NONCE_HEX_LEN,
    LAUNCH_NONCE_LEN, LaunchToken, WorkerLimits, decode_launch_nonce, encode_launch_nonce,
};
