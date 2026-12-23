//! Typed failures of the `WorkerConnection` protocol.
//!
//! Every failure a frame or message can produce is a distinct variant so that
//! the worker and the supervisor can classify a broken connection without
//! parsing error text.

use std::fmt;
use std::io;

use crate::connection::WorkerConnectionState;
use crate::frame::Channel;

/// A `WorkerConnection` protocol, framing, or transport failure.
#[derive(Debug)]
pub enum WorkerIpcError {
    /// A frame declared a payload larger than `MAX_FRAME_SIZE`.
    FrameTooLarge {
        /// The declared payload length.
        length: usize,
        /// The maximum accepted payload length.
        max: usize,
    },
    /// The input ended before a complete frame was available.
    TruncatedFrame {
        /// Bytes the frame required.
        expected: usize,
        /// Bytes actually available.
        available: usize,
    },
    /// The channel identifier is not defined by the protocol.
    UnknownChannel(u8),
    /// Bytes remained after the requested frame.
    TrailingBytes {
        /// Unconsumed bytes.
        remaining: usize,
    },
    /// A frame's channel does not match the lane its message kind belongs to.
    LaneMismatch {
        /// The message kind's canonical token.
        kind: &'static str,
        /// The channel the frame arrived on.
        channel: Channel,
    },
    /// The peer closed the connection.
    ConnectionClosed,
    /// A `WorkerConnection` state transition is not permitted.
    InvalidConnectionTransition {
        /// The state before the attempted transition.
        from: WorkerConnectionState,
        /// The state the caller attempted to enter.
        to: WorkerConnectionState,
    },
    /// The launch token is malformed, incomplete, or not readable.
    InvalidLaunchToken(String),
    /// A launch nonce is not the canonical hex encoding of 16 bytes.
    InvalidLaunchNonce(String),
    /// The peer's capability-declaration version does not match this build's.
    CapsVersionMismatch {
        /// The capability-declaration version this build speaks.
        expected: u32,
        /// The version the peer presented.
        received: u32,
    },
    /// The reserved control lane is full and refuses another message.
    ControlLaneSaturated {
        /// The control lane's message capacity.
        capacity: usize,
    },
    /// Lane limits are inconsistent (a low-water mark not below the high-water
    /// mark, or a zero high-water mark or control capacity).
    InvalidLaneLimits {
        /// The requested high-water mark in bytes.
        high_water_bytes: usize,
        /// The requested low-water mark in bytes.
        low_water_bytes: usize,
    },
    /// The peer violated the protocol (for example, a missing handshake).
    ProtocolViolation(String),
    /// Underlying I/O failure.
    Io(io::Error),
    /// A message payload could not be serialized or deserialized.
    Payload(serde_json::Error),
}

impl fmt::Display for WorkerIpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrameTooLarge { length, max } => {
                write!(
                    f,
                    "frame payload of {length} bytes exceeds the {max}-byte maximum"
                )
            }
            Self::TruncatedFrame {
                expected,
                available,
            } => {
                write!(
                    f,
                    "truncated frame: expected {expected} bytes, got {available}"
                )
            }
            Self::UnknownChannel(channel) => {
                write!(f, "unknown WorkerConnection channel 0x{channel:02x}")
            }
            Self::TrailingBytes { remaining } => {
                write!(f, "{remaining} trailing bytes after the frame")
            }
            Self::LaneMismatch { kind, channel } => write!(
                f,
                "message kind {kind} is not valid on channel 0x{:02x}",
                channel.as_u8()
            ),
            Self::ConnectionClosed => f.write_str("the WorkerConnection peer closed the pipe"),
            Self::InvalidConnectionTransition { from, to } => write!(
                f,
                "WorkerConnection cannot transition from {} to {}",
                from.as_str(),
                to.as_str()
            ),
            Self::InvalidLaunchToken(reason) => write!(f, "invalid launch token: {reason}"),
            Self::InvalidLaunchNonce(reason) => write!(f, "invalid launch nonce: {reason}"),
            Self::CapsVersionMismatch { expected, received } => write!(
                f,
                "capsVersion {received} does not match the supported version {expected}"
            ),
            Self::ControlLaneSaturated { capacity } => {
                write!(f, "the reserved control lane is full ({capacity} messages)")
            }
            Self::InvalidLaneLimits {
                high_water_bytes,
                low_water_bytes,
            } => write!(
                f,
                "invalid lane limits: low-water {low_water_bytes} must be below a non-zero high-water {high_water_bytes}"
            ),
            Self::ProtocolViolation(reason) => {
                write!(f, "WorkerConnection protocol violation: {reason}")
            }
            Self::Io(error) => write!(f, "WorkerConnection I/O error: {error}"),
            Self::Payload(error) => write!(f, "WorkerConnection payload error: {error}"),
        }
    }
}

impl std::error::Error for WorkerIpcError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Payload(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for WorkerIpcError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for WorkerIpcError {
    fn from(error: serde_json::Error) -> Self {
        Self::Payload(error)
    }
}
