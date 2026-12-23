//! `nirman-agents` — `AgentReasoningEngine` (TA §71), `DeepDeliberationRuntime`
//! (§72), `PrivateReasoningRuntime`, `StructuredReasoningSummarizer` (§55.1),
//! worker-role reasoning profiles, and the worker end of `WorkerConnection`.
//!
//! Linked by `NirmanWorker.exe` only (TA §57.1). This crate must never depend
//! on the ledger, policy engine, adapters, or provider client.
//!
//! # Authority boundary
//!
//! Everything here is a proposal. The crate never decides policy, never writes
//! the ledger, never calls a provider, and never opens a file, socket, or
//! process. It turns a supervisor-delivered `CYCLE_INPUT` into a `MODEL_CALL`
//! that names context *by reference*, turns normalized `MODEL_EVENT`s into
//! approved structured artifacts (never raw reasoning text), and builds an
//! `AgentProposal` for the supervisor's kernel to authorize. The deterministic
//! worker-side connection reducer in [`connection`] chooses the next worker
//! message from the supervisor's messages; encoding those messages to wire
//! frames belongs to the `NirmanWorker.exe` entry point that owns a serializer.
//!
//! # M5 scope
//!
//! [`engine::AgentReasoningEngine`] and [`engine::CycleReasoner`],
//! [`model_call::ModelCall`], [`model_event::ModelEvent`] parsing,
//! [`artifact::ReasoningArtifact`], [`proposal::AgentProposal`], and
//! [`connection::WorkerConnectionDriver`].
//!
//! # Reasoning-side milestone inputs
//!
//! These modules implement the reasoning half of later milestones. Each one
//! produces a proposal or an evaluation input only; the supervisor's
//! deterministic authorities remain the deciders:
//!
//! - [`goal_progress`] — completion-condition results and the TA §16.2 branch
//!   (M13);
//! - [`hook_reasoning`] — hook classification and disposition without
//!   permission bypass (M14);
//! - [`schedule_reasoning`] — whether a schedule trigger is due (M15);
//! - [`episode_evaluation`] — trajectory weakness and evaluation-run
//!   comparison (M27);
//! - [`improvement`] — recurring-failure clusters, improvement hypotheses,
//!   and proposal review levels (M28);
//! - [`canary`] — candidate comparison, promotion modes, and post-promotion
//!   signals (M29);
//! - [`self_development`] — the eight TA §25.1 self-development invariants
//!   (M23);
//! - [`compatibility`] — the `WorkerCompatibilityValidator` four-dimensional
//!   pre-dispatch audit (M125).

#![deny(missing_docs)]

pub mod artifact;
pub mod canary;
pub mod compatibility;
pub mod connection;
pub mod cycle;
pub mod engine;
pub mod episode_evaluation;
pub mod goal_progress;
pub mod hook_reasoning;
pub mod improvement;
pub mod model_call;
pub mod model_event;
pub mod proposal;
pub mod schedule_reasoning;
pub mod self_development;

mod wire;

/// The name of this crate, for structured logging.
pub const CRATE: &str = "nirman-agents";
