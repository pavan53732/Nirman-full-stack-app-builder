//! Observational runtime telemetry (TA §23.4; M19).
//!
//! TA §23.4: "Telemetry is observational and must not itself mark a task
//! complete." Build spec §72 makes AI usage telemetry with no
//! execution-authority semantics: tokens, provider requests, and elapsed time
//! never authorize, deny, throttle, degrade, pause, terminate, or complete
//! work. This module is therefore plain data with no method that touches the
//! evidence graph or a completion decision; it exists so the task view can
//! render progress without opening raw logs.

use nirman_domain::ids::CheckpointId;

/// Reported or estimated token usage of one task.
///
/// These counts are informational. They are never a budget and no component
/// may read them to authorize, deny, throttle, pause, or terminate work
/// (build spec §72).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenUsage {
    /// Input tokens reported or estimated by the provider.
    pub input_tokens: u64,
    /// Output tokens reported or estimated by the provider.
    pub output_tokens: u64,
    /// Reasoning tokens, when the provider reports them separately.
    pub reasoning_tokens: Option<u64>,
}

/// Observed local resource consumption of one task.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResourceUsage {
    /// Cumulative CPU time in milliseconds.
    pub cpu_time_ms: u64,
    /// Peak working-set memory in bytes.
    pub peak_memory_bytes: u64,
    /// Disk occupied by the task's workspace and registered outputs, in bytes.
    pub disk_bytes: u64,
    /// Live process count attributed to the task.
    pub process_count: u32,
}

/// One structured telemetry sample of a task (TA §23.4).
///
/// The fields are exactly the M19 telemetry surface: elapsed time, turns,
/// provider requests, token/resource usage, active workers, last checkpoint,
/// current blocker, and next action, plus retries from TA §23.4. Every field
/// is a report of what was observed; none of them can change task state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeTelemetry {
    /// When the sample was taken, in milliseconds since the Unix epoch.
    pub sampled_at_ms: u64,
    /// Elapsed task time in milliseconds.
    pub elapsed_ms: u64,
    /// Model turns completed.
    pub turns: u64,
    /// Provider requests issued.
    pub provider_requests: u64,
    /// Provider or tool retries issued.
    pub retries: u64,
    /// Token usage, when the provider exposes it.
    pub token_usage: Option<TokenUsage>,
    /// Local resource consumption, when measured.
    pub resource_usage: Option<ResourceUsage>,
    /// Workers active at the sampling instant.
    pub active_workers: u32,
    /// The most recent validated checkpoint.
    pub last_checkpoint_id: Option<CheckpointId>,
    /// The dependency, failure, approval, or environment issue blocking
    /// progress, when one is known.
    pub current_blocker: Option<String>,
    /// The next planned action or recovery strategy, when one is known.
    pub next_action: Option<String>,
}
