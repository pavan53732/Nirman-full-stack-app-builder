//! The provider-neutral request (SCHEMAS §2.20 `ModelRequest`, TA §24.4, §48.2).

use nirman_domain::provider::ReasoningSettings;
use serde::{Deserialize, Serialize};

/// One provider-neutral model request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRequest {
    /// Nirman request identity, echoed on every attempt and usage record.
    pub request_id: String,
    /// Owning task.
    pub task_id: String,
    /// Owning worker.
    pub worker_id: String,
    /// Owning session (TA §48.2).
    #[serde(default)]
    pub session_id: Option<String>,
    /// Owning conversation, when one exists.
    pub conversation_id: Option<String>,
    /// Trace identity for cross-component correlation (TA §48.2).
    #[serde(default)]
    pub trace_id: Option<String>,
    /// Model identity; when empty the profile's model is used.
    pub model_id: String,
    /// System instructions.
    pub system_instructions: Option<String>,
    /// Conversation turns, as `{ "role": ..., "content": ... }` items.
    pub messages_or_input_items: Vec<serde_json::Value>,
    /// Tool definitions.
    pub tools: Vec<serde_json::Value>,
    /// Required response schema, when structured output is demanded.
    pub response_schema_optional: Option<serde_json::Value>,
    /// Input modalities.
    pub modalities: Vec<String>,
    /// Context references the request relies on.
    pub context_references: Vec<String>,
    /// Classification of the context the request carries (TA §48.2).
    #[serde(default)]
    pub context_classification: Option<String>,
    /// The tool policy governing which tools may be called (TA §48.2).
    #[serde(default)]
    pub tool_policy: Option<serde_json::Value>,
    /// The maximum context the request may occupy, in tokens (TA §48.2).
    #[serde(default)]
    pub maximum_context_limit: Option<u64>,
    /// Sampling temperature.
    pub temperature_optional: Option<f32>,
    /// Reasoning settings.
    pub reasoning_settings: Option<ReasoningSettings>,
    /// Provider service tier.
    pub service_tier_optional: Option<String>,
    /// Whether the caller expects a stream.
    pub stream: bool,
    /// Whether a provider background operation is requested.
    pub provider_background_optional: Option<String>,
    /// Cancellation correlation, when the caller supplies one.
    pub cancellation_signal: Option<String>,
    /// Privacy labels carried into the request.
    pub privacy_labels: Vec<String>,
}

impl ModelRequest {
    /// A single-user-turn text request.
    pub fn text(request_id: &str, task_id: &str, worker_id: &str, prompt: &str) -> Self {
        Self {
            request_id: request_id.to_string(),
            task_id: task_id.to_string(),
            worker_id: worker_id.to_string(),
            session_id: None,
            conversation_id: None,
            trace_id: None,
            model_id: String::new(),
            system_instructions: None,
            messages_or_input_items: vec![serde_json::json!({
                "role": "user",
                "content": prompt
            })],
            tools: Vec::new(),
            response_schema_optional: None,
            modalities: vec!["text".into()],
            context_references: Vec::new(),
            context_classification: None,
            tool_policy: None,
            maximum_context_limit: None,
            temperature_optional: None,
            reasoning_settings: None,
            service_tier_optional: None,
            stream: false,
            provider_background_optional: None,
            cancellation_signal: None,
            privacy_labels: vec!["project".into()],
        }
    }
}
