//! The library surface of `NirmanSupervisor.exe`.
//!
//! The binary owns the command loop and the presentation-facing dispatch; the
//! library exposes the process-facing pieces that integration tests must drive
//! directly, such as the real [`worker_host::WorkerHostTransport`] behind the
//! kernel's `WorkerTransport` trait (TA §3.5, §57.11; milestone M5 work
//! item 10), and the one scoped Win32 FFI module ADR-267 licenses
//! ([`win32_pipe`]).
//!
//! It also exposes the command handlers themselves ([`orchestration`] and the
//! [`conversation_commands`], [`decisions`], [`preview_commands`], and
//! [`worker_commands`] modules they serve) beside the durable
//! [`evidence_projection`] the promotion gate reads, so a command's behavior can
//! be driven without a pipe or a process.

#![deny(missing_docs)]

pub mod conversation_commands;
pub mod decisions;
pub mod evidence_projection;
pub mod orchestration;
pub mod preview_commands;
pub mod skill_admission;
pub mod terminal_commands;
pub mod worker_commands;

#[cfg(windows)]
pub mod win32_pipe;
#[cfg(windows)]
pub mod worker_host;
