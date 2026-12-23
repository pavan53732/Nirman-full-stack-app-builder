//! Streaming normalization (TA §24.4, §24.6, §48.2; SCHEMAS §2.22).
//!
//! A provider stream is decoded from server-sent events into the canonical
//! `ModelEvent` sequence, then accumulated into one [`NormalizedResponse`]:
//!
//! ```text
//! SSE bytes → SseDecoder → protocol frame → ModelEvent → StreamAccumulator
//!                                                       → NormalizedResponse
//! ```
//!
//! Two invariants are enforced here rather than trusted to the provider:
//!
//! - **No partial delta executes.** A tool call becomes a
//!   [`ResponseBlock::ToolCall`] only after the provider marks it complete (or
//!   the stream ends normally). A truncated argument fragment is a typed
//!   failure, never a call with half its JSON.
//! - **No private reasoning is retained.** A reasoning delta is counted and
//!   recorded as an event of type `reasoning_delta`, but its content is never
//!   stored on the event, in the accumulator, or in the normalized response
//!   (AGENTS.md §4; ADR-184).
//!
//! Events are applied by sequence, never arrival order. A replayed event with
//! an already-seen sequence and identical payload is ignored; a conflicting
//! duplicate or a sequence gap is a typed failure, so a reconnecting consumer
//! cannot silently splice two streams together.

use crate::normalize::{estimate_tokens, finish_reason_for, parse_usage, resolve_reasoning_effort};
use crate::request::ModelRequest;
use nirman_domain::provider::{
    FinishReason, NormalizedResponse, ProviderFailure, ProviderProfile, ReasoningEffortOutcome,
    ResponseBlock, TokenUsage, UsageSource,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The `ModelEvent.type` tokens (SCHEMAS §2.22).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelEventType {
    /// The request started.
    Started,
    /// A text delta.
    TextDelta,
    /// A reasoning delta. Its content is never retained.
    ReasoningDelta,
    /// A tool-call delta.
    ToolCallDelta,
    /// A complete tool call.
    ToolCallComplete,
    /// Usage telemetry.
    Usage,
    /// The response completed.
    Completed,
    /// The response failed.
    Failed,
    /// The response was cancelled.
    Cancelled,
}

impl ModelEventType {
    /// The canonical wire token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::TextDelta => "text_delta",
            Self::ReasoningDelta => "reasoning_delta",
            Self::ToolCallDelta => "tool_call_delta",
            Self::ToolCallComplete => "tool_call_complete",
            Self::Usage => "usage",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    /// Parse a canonical token.
    pub fn from_token(token: &str) -> Option<Self> {
        match token {
            "started" => Some(Self::Started),
            "text_delta" => Some(Self::TextDelta),
            "reasoning_delta" => Some(Self::ReasoningDelta),
            "tool_call_delta" => Some(Self::ToolCallDelta),
            "tool_call_complete" => Some(Self::ToolCallComplete),
            "usage" => Some(Self::Usage),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    /// Whether this event ends the stream.
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

/// One tool-call fragment (SCHEMAS §2.22 `toolCallOptional`).
///
/// `index` is the provider's per-response call position, which is what ties
/// fragments together when a provider omits the call identity on a delta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallDelta {
    /// The provider's call position in this response.
    pub index: usize,
    /// Provider-issued call identity, when this fragment carries it.
    pub call_id: String,
    /// Tool name, when this fragment carries it.
    pub name: Option<String>,
    /// The argument JSON fragment.
    pub arguments_delta: String,
}

/// One normalized model event (SCHEMAS §2.22).
///
/// This is the producer side of the schema: the provider adapter emits it and
/// the supervisor persists it. `content_optional` holds text only; a
/// `reasoning_delta` never carries content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelEvent {
    /// The logical request identity.
    pub request_id: String,
    /// Monotonic stream sequence, from zero.
    pub sequence: u64,
    /// The event type.
    #[serde(rename = "type")]
    pub event_type: ModelEventType,
    /// The provider's own event name, when it has one.
    pub provider_event_type_optional: Option<String>,
    /// Text content for a text delta.
    pub content_optional: Option<serde_json::Value>,
    /// The tool-call fragment, for tool events.
    pub tool_call_optional: Option<ToolCallDelta>,
    /// Usage telemetry.
    pub usage_optional: Option<TokenUsage>,
    /// The provider finish reason.
    pub finish_reason_optional: Option<String>,
    /// The provider-issued request identity.
    pub request_id_from_provider_optional: Option<String>,
    /// Redacted error text for a failed event.
    pub error_optional: Option<String>,
    /// Creation time, RFC 3339.
    pub created_at: String,
}

impl ModelEvent {
    /// A bare event with every optional field empty.
    fn new(
        request_id: &str,
        sequence: u64,
        event_type: ModelEventType,
        provider_event_type: Option<String>,
        created_at: &str,
    ) -> Self {
        Self {
            request_id: request_id.to_string(),
            sequence,
            event_type,
            provider_event_type_optional: provider_event_type,
            content_optional: None,
            tool_call_optional: None,
            usage_optional: None,
            finish_reason_optional: None,
            request_id_from_provider_optional: None,
            error_optional: None,
            created_at: created_at.to_string(),
        }
    }

    /// Whether this event ends the stream.
    pub const fn is_terminal(&self) -> bool {
        self.event_type.is_terminal()
    }
}

/// One decoded server-sent event frame.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SseFrame {
    /// The `event:` field, when the provider names the event.
    pub event: Option<String>,
    /// The `id:` field, when the provider supplies one.
    pub id: Option<String>,
    /// The joined `data:` payload.
    pub data: String,
}

impl SseFrame {
    /// Whether this is the OpenAI-style end-of-stream marker.
    pub fn is_done(&self) -> bool {
        self.data.trim() == "[DONE]"
    }
}

/// An incremental server-sent-event decoder.
///
/// Chunks may split a frame anywhere, including inside a line ending or a
/// multi-byte character, so the decoder buffers until a blank line closes the
/// frame.
#[derive(Debug, Default)]
pub struct SseDecoder {
    buffer: String,
}

impl SseDecoder {
    /// An empty decoder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one transport chunk and return every complete frame it closed.
    pub fn push(&mut self, chunk: &str) -> Vec<SseFrame> {
        self.buffer.push_str(chunk);
        // Normalize CRLF only once both bytes are present; a trailing lone CR
        // waits for the next chunk.
        self.buffer = self.buffer.replace("\r\n", "\n");
        let mut frames = Vec::new();
        while let Some(index) = self.buffer.find("\n\n") {
            let block: String = self.buffer.drain(..index + 2).collect();
            if let Some(frame) = parse_sse_block(&block) {
                frames.push(frame);
            }
        }
        frames
    }

    /// Flush a trailing frame that the transport closed without a blank line.
    pub fn finish(&mut self) -> Option<SseFrame> {
        let block = std::mem::take(&mut self.buffer);
        parse_sse_block(&block)
    }
}

/// Parse one complete SSE block into a frame, if it carries data.
fn parse_sse_block(block: &str) -> Option<SseFrame> {
    let mut frame = SseFrame::default();
    let mut data: Vec<&str> = Vec::new();
    for line in block.lines() {
        if line.starts_with(':') {
            continue;
        }
        let (field, value) = match line.split_once(':') {
            Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
            None => (line, ""),
        };
        match field {
            "event" => frame.event = Some(value.to_string()),
            "id" => frame.id = Some(value.to_string()),
            "data" => data.push(value),
            _ => {}
        }
    }
    if data.is_empty() {
        return None;
    }
    frame.data = data.join("\n");
    Some(frame)
}

/// The context every normalized event carries.
struct FrameContext<'a> {
    request_id: &'a str,
    created_at: &'a str,
    provider_request_id: Option<String>,
}

/// Normalizes provider stream frames into the canonical `ModelEvent` sequence.
///
/// One instance serves one logical request. Sequence numbers are assigned here
/// and never reused, so a consumer can detect a gap or a replay.
pub struct StreamNormalizer<'a> {
    profile: &'a ProviderProfile,
    context: FrameContext<'a>,
    decoder: SseDecoder,
    sequence: u64,
    started: bool,
    finish_seen: bool,
    done: bool,
    /// Content-block indices opened as tool calls, for the message protocol,
    /// whose `content_block_stop` is shared with text blocks.
    tool_blocks: std::collections::BTreeSet<usize>,
}

impl<'a> StreamNormalizer<'a> {
    /// A normalizer for one logical request.
    ///
    /// `created_at` is the RFC 3339 timestamp stamped on every event; the
    /// caller supplies it so normalization stays deterministic.
    pub fn new(profile: &'a ProviderProfile, request_id: &'a str, created_at: &'a str) -> Self {
        Self {
            profile,
            context: FrameContext {
                request_id,
                created_at,
                provider_request_id: None,
            },
            decoder: SseDecoder::new(),
            sequence: 0,
            started: false,
            finish_seen: false,
            done: false,
            tool_blocks: std::collections::BTreeSet::new(),
        }
    }

    /// The next sequence number that will be assigned.
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    /// Whether the provider sent its end-of-stream marker.
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Feed one transport chunk and return the events it completed.
    pub fn push_chunk(&mut self, chunk: &str) -> Result<Vec<ModelEvent>, ProviderFailure> {
        let frames = self.decoder.push(chunk);
        self.frames(frames)
    }

    /// Flush a stream the transport closed without a trailing blank line.
    pub fn finish(&mut self) -> Result<Vec<ModelEvent>, ProviderFailure> {
        match self.decoder.finish() {
            Some(frame) => self.frames(vec![frame]),
            None => Ok(Vec::new()),
        }
    }

    fn frames(&mut self, frames: Vec<SseFrame>) -> Result<Vec<ModelEvent>, ProviderFailure> {
        let mut events = Vec::new();
        for frame in frames {
            if self.done {
                break;
            }
            if frame.is_done() {
                self.done = true;
                continue;
            }
            let value: serde_json::Value = serde_json::from_str(&frame.data).map_err(|error| {
                ProviderFailure::InvalidResponse {
                    detail: format!("stream frame is not valid JSON: {error}"),
                }
            })?;
            if self.context.provider_request_id.is_none() {
                self.context.provider_request_id = provider_request_id(self.profile, &value);
            }
            if !self.started {
                self.started = true;
                let mut started = ModelEvent::new(
                    self.context.request_id,
                    self.sequence,
                    ModelEventType::Started,
                    frame.event.clone(),
                    self.context.created_at,
                );
                started.request_id_from_provider_optional =
                    self.context.provider_request_id.clone();
                self.sequence += 1;
                events.push(started);
            }
            let mut normalized = normalize_frame(
                self.profile,
                &frame,
                &value,
                &self.context,
                self.sequence,
                self.finish_seen,
                &mut self.tool_blocks,
            )?;
            for event in &mut normalized {
                event.request_id_from_provider_optional = self
                    .context
                    .provider_request_id
                    .clone()
                    .or_else(|| event.request_id_from_provider_optional.clone());
                if event.event_type == ModelEventType::Completed {
                    self.finish_seen = true;
                }
            }
            self.sequence += normalized.len() as u64;
            events.append(&mut normalized);
        }
        Ok(events)
    }
}

/// The provider-issued request identity, from whichever field the protocol uses.
fn provider_request_id(profile: &ProviderProfile, value: &serde_json::Value) -> Option<String> {
    use nirman_domain::provider::Protocol;
    let candidate = match profile.protocol {
        Protocol::Messages => value
            .get("message")
            .and_then(|message| message.get("id"))
            .or_else(|| value.get("id")),
        Protocol::Responses => value
            .get("response")
            .and_then(|response| response.get("id"))
            .or_else(|| value.get("response_id")),
        _ => value.get("id"),
    };
    candidate.and_then(|id| id.as_str()).map(str::to_string)
}

/// Normalize one provider frame into zero or more events.
#[allow(clippy::too_many_arguments)]
fn normalize_frame(
    profile: &ProviderProfile,
    frame: &SseFrame,
    value: &serde_json::Value,
    context: &FrameContext<'_>,
    sequence: u64,
    finish_seen: bool,
    tool_blocks: &mut std::collections::BTreeSet<usize>,
) -> Result<Vec<ModelEvent>, ProviderFailure> {
    use nirman_domain::provider::Protocol;
    let mut events = Vec::new();
    let provider_type = frame.event.clone().or_else(|| {
        value
            .get("type")
            .and_then(|v| v.as_str())
            .map(str::to_string)
    });
    let event_type = provider_type.as_deref();
    match profile.protocol {
        Protocol::ChatCompletions => chat_frame(value, context, sequence, &mut events),
        Protocol::Messages => messages_frame(
            value,
            event_type,
            context,
            sequence,
            &mut events,
            tool_blocks,
        ),
        Protocol::Responses => responses_frame(value, event_type, context, sequence, &mut events),
        Protocol::Custom => {
            if let Some(text) = value.get("text").and_then(|v| v.as_str()) {
                let mut event = ModelEvent::new(
                    context.request_id,
                    sequence,
                    ModelEventType::TextDelta,
                    provider_type.clone(),
                    context.created_at,
                );
                event.content_optional = Some(serde_json::json!(text));
                events.push(event);
            }
        }
    }
    if finish_seen {
        // Only usage telemetry may follow the terminal event.
        events.retain(|event| event.event_type == ModelEventType::Usage);
    }
    // Renumber after filtering so the emitted sequence stays contiguous: a
    // consumer must be able to detect a gap, and a dropped event must not
    // leave a phantom hole.
    for (offset, event) in events.iter_mut().enumerate() {
        event.sequence = sequence + offset as u64;
    }
    Ok(events)
}

fn text_event(
    context: &FrameContext<'_>,
    sequence: u64,
    provider_type: Option<String>,
    text: &str,
) -> ModelEvent {
    let mut event = ModelEvent::new(
        context.request_id,
        sequence,
        ModelEventType::TextDelta,
        provider_type,
        context.created_at,
    );
    event.content_optional = Some(serde_json::json!(text));
    event
}

fn reasoning_event(
    context: &FrameContext<'_>,
    sequence: u64,
    provider_type: Option<String>,
) -> ModelEvent {
    // The provider's reasoning text is deliberately not copied: only the fact
    // that a reasoning delta occurred is retained (AGENTS.md §4; ADR-184).
    ModelEvent::new(
        context.request_id,
        sequence,
        ModelEventType::ReasoningDelta,
        provider_type,
        context.created_at,
    )
}

fn tool_delta_event(
    context: &FrameContext<'_>,
    sequence: u64,
    provider_type: Option<String>,
    delta: ToolCallDelta,
) -> ModelEvent {
    let mut event = ModelEvent::new(
        context.request_id,
        sequence,
        ModelEventType::ToolCallDelta,
        provider_type,
        context.created_at,
    );
    event.tool_call_optional = Some(delta);
    event
}

fn tool_complete_event(
    context: &FrameContext<'_>,
    sequence: u64,
    provider_type: Option<String>,
    delta: ToolCallDelta,
) -> ModelEvent {
    let mut event = ModelEvent::new(
        context.request_id,
        sequence,
        ModelEventType::ToolCallComplete,
        provider_type,
        context.created_at,
    );
    event.tool_call_optional = Some(delta);
    event
}

fn usage_event(
    context: &FrameContext<'_>,
    sequence: u64,
    provider_type: Option<String>,
    usage: TokenUsage,
) -> ModelEvent {
    let mut event = ModelEvent::new(
        context.request_id,
        sequence,
        ModelEventType::Usage,
        provider_type,
        context.created_at,
    );
    event.usage_optional = Some(usage);
    event
}

fn completed_event(
    context: &FrameContext<'_>,
    sequence: u64,
    provider_type: Option<String>,
    finish_reason: Option<String>,
) -> ModelEvent {
    let mut event = ModelEvent::new(
        context.request_id,
        sequence,
        ModelEventType::Completed,
        provider_type,
        context.created_at,
    );
    event.finish_reason_optional = finish_reason;
    event
}

fn failed_event(
    context: &FrameContext<'_>,
    sequence: u64,
    provider_type: Option<String>,
    error: &str,
) -> ModelEvent {
    let mut event = ModelEvent::new(
        context.request_id,
        sequence,
        ModelEventType::Failed,
        provider_type,
        context.created_at,
    );
    event.error_optional = Some(error.to_string());
    event
}

/// The `arguments` field as a string fragment.
fn arguments_fragment(arguments: Option<&serde_json::Value>) -> String {
    match arguments {
        Some(serde_json::Value::String(raw)) => raw.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

fn chat_frame(
    value: &serde_json::Value,
    context: &FrameContext<'_>,
    sequence: u64,
    events: &mut Vec<ModelEvent>,
) {
    if let Some(error) = value.get("error").filter(|error| !error.is_null()) {
        let message = error
            .get("message")
            .and_then(|v| v.as_str())
            .or_else(|| error.as_str())
            .unwrap_or("provider stream error");
        events.push(failed_event(
            context,
            sequence,
            Some("error".to_string()),
            message,
        ));
        return;
    }
    if let Some(choice) = value
        .get("choices")
        .and_then(|v| v.as_array())
        .and_then(|choices| choices.first())
    {
        let delta = choice.get("delta").unwrap_or(&serde_json::Value::Null);
        match delta.get("content") {
            Some(serde_json::Value::String(text)) if !text.is_empty() => {
                events.push(text_event(context, sequence, None, text));
            }
            Some(serde_json::Value::Array(parts)) => {
                for part in parts {
                    if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                        events.push(text_event(context, sequence, None, text));
                    }
                }
            }
            _ => {}
        }
        if let Some(refusal) = delta.get("refusal").and_then(|v| v.as_str()) {
            events.push(text_event(
                context,
                sequence,
                Some("refusal".into()),
                refusal,
            ));
        }
        for key in ["reasoning_content", "reasoning"] {
            if delta.get(key).and_then(|v| v.as_str()).is_some() {
                events.push(reasoning_event(context, sequence, Some(key.to_string())));
            }
        }
        if let Some(calls) = delta.get("tool_calls").and_then(|v| v.as_array()) {
            for (position, call) in calls.iter().enumerate() {
                let index = call
                    .get("index")
                    .and_then(|v| v.as_u64())
                    .map(|index| index as usize)
                    .unwrap_or(position);
                let function = call.get("function").unwrap_or(call);
                events.push(tool_delta_event(
                    context,
                    sequence,
                    None,
                    ToolCallDelta {
                        index,
                        call_id: call
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string(),
                        name: function
                            .get("name")
                            .and_then(|v| v.as_str())
                            .map(str::to_string),
                        arguments_delta: arguments_fragment(function.get("arguments")),
                    },
                ));
            }
        }
        if let Some(reason) = choice.get("finish_reason").and_then(|v| v.as_str()) {
            events.push(completed_event(
                context,
                sequence,
                None,
                Some(reason.to_string()),
            ));
        }
    }
    if let Some(usage) = value.get("usage").filter(|usage| !usage.is_null())
        && let Some(parsed) = parse_usage(&serde_json::json!({ "usage": usage }))
    {
        events.push(usage_event(context, sequence, None, parsed));
    }
}

fn messages_frame(
    value: &serde_json::Value,
    event_type: Option<&str>,
    context: &FrameContext<'_>,
    sequence: u64,
    events: &mut Vec<ModelEvent>,
    tool_blocks: &mut std::collections::BTreeSet<usize>,
) {
    let kind = value
        .get("type")
        .and_then(|v| v.as_str())
        .or(event_type)
        .unwrap_or_default();
    match kind {
        "message_start" => {
            if let Some(message) = value.get("message") {
                let usage = message.get("usage");
                if let Some(parsed) =
                    usage.and_then(|usage| parse_usage(&serde_json::json!({ "usage": usage })))
                {
                    events.push(usage_event(context, sequence, Some(kind.into()), parsed));
                }
            }
        }
        "content_block_start" => {
            let index = value.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            if let Some(block) = value.get("content_block") {
                match block.get("type").and_then(|v| v.as_str()) {
                    Some("text") => {
                        if let Some(text) = block.get("text").and_then(|v| v.as_str())
                            && !text.is_empty()
                        {
                            events.push(text_event(context, sequence, Some(kind.into()), text));
                        }
                    }
                    Some("tool_use") => {
                        tool_blocks.insert(index);
                        events.push(tool_delta_event(
                            context,
                            sequence,
                            Some(kind.into()),
                            ToolCallDelta {
                                index,
                                call_id: block
                                    .get("id")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_default()
                                    .to_string(),
                                name: block
                                    .get("name")
                                    .and_then(|v| v.as_str())
                                    .map(str::to_string),
                                arguments_delta: String::new(),
                            },
                        ));
                    }
                    _ => {}
                }
            }
        }
        "content_block_delta" => {
            let index = value.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            if let Some(delta) = value.get("delta") {
                match delta.get("type").and_then(|v| v.as_str()) {
                    Some("text_delta") => {
                        if let Some(text) = delta.get("text").and_then(|v| v.as_str()) {
                            events.push(text_event(context, sequence, Some(kind.into()), text));
                        }
                    }
                    Some("input_json_delta") => {
                        events.push(tool_delta_event(
                            context,
                            sequence,
                            Some(kind.into()),
                            ToolCallDelta {
                                index,
                                call_id: String::new(),
                                name: None,
                                arguments_delta: delta
                                    .get("partial_json")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_default()
                                    .to_string(),
                            },
                        ));
                    }
                    Some("thinking_delta") => {
                        events.push(reasoning_event(context, sequence, Some(kind.into())));
                    }
                    _ => {}
                }
            }
        }
        "content_block_stop" => {
            let index = value.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            // The stop event is shared by text and tool blocks; only a block
            // that opened as `tool_use` completes a tool call.
            if tool_blocks.remove(&index) {
                events.push(tool_complete_event(
                    context,
                    sequence,
                    Some(kind.into()),
                    ToolCallDelta {
                        index,
                        call_id: String::new(),
                        name: None,
                        arguments_delta: String::new(),
                    },
                ));
            }
        }
        "message_delta" => {
            if let Some(usage) = value.get("usage")
                && let Some(parsed) = parse_usage(&serde_json::json!({ "usage": usage }))
            {
                events.push(usage_event(context, sequence, Some(kind.into()), parsed));
            }
            if let Some(reason) = value
                .get("delta")
                .and_then(|delta| delta.get("stop_reason"))
                .and_then(|v| v.as_str())
            {
                events.push(completed_event(
                    context,
                    sequence,
                    Some(kind.into()),
                    Some(reason.to_string()),
                ));
            }
        }
        "message_stop" => {
            events.push(completed_event(context, sequence, Some(kind.into()), None));
        }
        "error" => {
            let message = value
                .get("error")
                .and_then(|error| error.get("message"))
                .and_then(|v| v.as_str())
                .unwrap_or("provider stream error");
            events.push(failed_event(context, sequence, Some(kind.into()), message));
        }
        _ => {}
    }
}

fn responses_frame(
    value: &serde_json::Value,
    event_type: Option<&str>,
    context: &FrameContext<'_>,
    sequence: u64,
    events: &mut Vec<ModelEvent>,
) {
    let kind = value
        .get("type")
        .and_then(|v| v.as_str())
        .or(event_type)
        .unwrap_or_default();
    let index = value
        .get("output_index")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    match kind {
        "response.output_text.delta" | "response.refusal.delta" => {
            if let Some(text) = value.get("delta").and_then(|v| v.as_str()) {
                events.push(text_event(context, sequence, Some(kind.into()), text));
            }
        }
        "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
            events.push(reasoning_event(context, sequence, Some(kind.into())));
        }
        "response.output_item.added" => {
            if let Some(item) = value.get("item")
                && item.get("type").and_then(|v| v.as_str()) == Some("function_call")
            {
                events.push(tool_delta_event(
                    context,
                    sequence,
                    Some(kind.into()),
                    ToolCallDelta {
                        index,
                        call_id: item
                            .get("call_id")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string(),
                        name: item
                            .get("name")
                            .and_then(|v| v.as_str())
                            .map(str::to_string),
                        arguments_delta: String::new(),
                    },
                ));
            }
        }
        "response.function_call_arguments.delta" => {
            events.push(tool_delta_event(
                context,
                sequence,
                Some(kind.into()),
                ToolCallDelta {
                    index,
                    call_id: String::new(),
                    name: None,
                    arguments_delta: value
                        .get("delta")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                },
            ));
        }
        "response.output_item.done" => {
            if let Some(item) = value.get("item")
                && item.get("type").and_then(|v| v.as_str()) == Some("function_call")
            {
                events.push(tool_complete_event(
                    context,
                    sequence,
                    Some(kind.into()),
                    ToolCallDelta {
                        index,
                        call_id: item
                            .get("call_id")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string(),
                        name: item
                            .get("name")
                            .and_then(|v| v.as_str())
                            .map(str::to_string),
                        arguments_delta: arguments_fragment(item.get("arguments")),
                    },
                ));
            }
        }
        "response.completed" | "response.incomplete" => {
            if let Some(response) = value.get("response") {
                if let Some(parsed) = response
                    .get("usage")
                    .and_then(|usage| parse_usage(&serde_json::json!({ "usage": usage })))
                {
                    events.push(usage_event(context, sequence, Some(kind.into()), parsed));
                }
                let reason = response
                    .get("incomplete_details")
                    .and_then(|details| details.get("reason"))
                    .and_then(|v| v.as_str())
                    .or_else(|| response.get("status").and_then(|v| v.as_str()));
                events.push(completed_event(
                    context,
                    sequence,
                    Some(kind.into()),
                    reason.map(str::to_string),
                ));
            } else {
                events.push(completed_event(context, sequence, Some(kind.into()), None));
            }
        }
        "response.failed" => {
            let message = value
                .get("response")
                .and_then(|response| response.get("error"))
                .and_then(|error| error.get("message"))
                .and_then(|v| v.as_str())
                .or_else(|| value.get("message").and_then(|v| v.as_str()))
                .unwrap_or("provider reported a failed response");
            events.push(failed_event(context, sequence, Some(kind.into()), message));
        }
        "error" => {
            let message = value
                .get("message")
                .and_then(|v| v.as_str())
                .or_else(|| {
                    value
                        .get("error")
                        .and_then(|error| error.get("message"))
                        .and_then(|v| v.as_str())
                })
                .unwrap_or("provider stream error");
            events.push(failed_event(context, sequence, Some(kind.into()), message));
        }
        _ => {}
    }
}

/// A partially received tool call.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct PartialToolCall {
    call_id: String,
    name: Option<String>,
    arguments: String,
    complete: bool,
}

/// The result of observing one event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamStep {
    /// The event advanced the stream.
    Recorded,
    /// The event replayed an already-recorded sequence with identical content.
    DuplicateIgnored,
    /// The event was the terminal event.
    Terminal,
}

/// The terminal condition of a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Terminal {
    Completed,
    Failed(String),
    Cancelled,
}

/// Accumulates the canonical event sequence into one normalized response.
///
/// The accumulator is the place where a fragmented delta either becomes a
/// complete block or a typed failure; it never hands a partial tool call to a
/// caller that could execute it.
#[derive(Debug)]
pub struct StreamAccumulator {
    request_id: String,
    provider_profile_id: String,
    model_id: String,
    reasoning_effort: Option<ReasoningEffortOutcome>,
    next_sequence: u64,
    seen: BTreeMap<u64, u64>,
    text: String,
    tool_calls: BTreeMap<usize, PartialToolCall>,
    completed_tool_calls: BTreeMap<usize, ResponseBlock>,
    usage: Option<TokenUsage>,
    finish_reason: Option<FinishReason>,
    provider_request_id: Option<String>,
    reasoning_delta_count: u64,
    terminal: Option<Terminal>,
}

impl StreamAccumulator {
    /// An accumulator for one logical request.
    pub fn new(request: &ModelRequest, profile: &ProviderProfile) -> Self {
        Self {
            request_id: request.request_id.clone(),
            provider_profile_id: profile.provider_profile_id.clone(),
            model_id: if request.model_id.is_empty() {
                profile.model_id.clone()
            } else {
                request.model_id.clone()
            },
            reasoning_effort: resolve_reasoning_effort(profile, request),
            next_sequence: 0,
            seen: BTreeMap::new(),
            text: String::new(),
            tool_calls: BTreeMap::new(),
            completed_tool_calls: BTreeMap::new(),
            usage: None,
            finish_reason: None,
            provider_request_id: None,
            reasoning_delta_count: 0,
            terminal: None,
        }
    }

    /// The next expected sequence number.
    pub fn next_sequence(&self) -> u64 {
        self.next_sequence
    }

    /// The provider-issued request identity observed so far.
    pub fn provider_request_id(&self) -> Option<&str> {
        self.provider_request_id.as_deref()
    }

    /// The number of reasoning deltas observed. Their content was discarded.
    pub fn reasoning_delta_count(&self) -> u64 {
        self.reasoning_delta_count
    }

    /// The usage observed so far.
    pub fn usage(&self) -> Option<&TokenUsage> {
        self.usage.as_ref()
    }

    /// Whether the terminal event has been observed.
    pub fn is_terminal(&self) -> bool {
        self.terminal.is_some()
    }

    /// Apply one event by sequence.
    ///
    /// A replayed event with an identical payload is ignored. A conflicting
    /// duplicate or a sequence gap is a typed failure: the stream cannot be
    /// trusted until it is replayed from a durable boundary.
    pub fn observe(&mut self, event: ModelEvent) -> Result<StreamStep, ProviderFailure> {
        if event.request_id != self.request_id {
            return Err(ProviderFailure::InvalidResponse {
                detail: format!(
                    "stream event belongs to request {} but was applied to {}",
                    event.request_id, self.request_id
                ),
            });
        }
        let fingerprint = event_fingerprint(&event);
        if let Some(previous) = self.seen.get(&event.sequence) {
            return if *previous == fingerprint {
                Ok(StreamStep::DuplicateIgnored)
            } else {
                Err(ProviderFailure::InvalidResponse {
                    detail: format!(
                        "conflicting duplicate stream event at sequence {}",
                        event.sequence
                    ),
                })
            };
        }
        if event.sequence != self.next_sequence {
            return Err(ProviderFailure::InvalidResponse {
                detail: format!(
                    "stream sequence gap: expected {} but received {}",
                    self.next_sequence, event.sequence
                ),
            });
        }
        if self.terminal.is_some() && event.event_type != ModelEventType::Usage {
            return Err(ProviderFailure::InvalidResponse {
                detail: format!(
                    "stream event {} arrived after the terminal event",
                    event.event_type.as_str()
                ),
            });
        }
        self.apply(&event)?;
        self.seen.insert(event.sequence, fingerprint);
        self.next_sequence += 1;
        if self.terminal.is_some() {
            Ok(StreamStep::Terminal)
        } else {
            Ok(StreamStep::Recorded)
        }
    }

    fn apply(&mut self, event: &ModelEvent) -> Result<(), ProviderFailure> {
        if let Some(provider_id) = &event.request_id_from_provider_optional {
            self.provider_request_id = Some(provider_id.clone());
        }
        match event.event_type {
            ModelEventType::Started => {}
            ModelEventType::TextDelta => {
                if let Some(serde_json::Value::String(text)) = &event.content_optional {
                    self.text.push_str(text);
                }
            }
            ModelEventType::ReasoningDelta => {
                // Content is never read: the provider's private reasoning is
                // not retained (AGENTS.md §4; ADR-184).
                self.reasoning_delta_count += 1;
            }
            ModelEventType::ToolCallDelta => {
                let delta = event.tool_call_optional.as_ref().ok_or_else(|| {
                    ProviderFailure::InvalidResponse {
                        detail: "tool_call_delta carries no tool call".to_string(),
                    }
                })?;
                let partial = self.tool_calls.entry(delta.index).or_default();
                if partial.complete {
                    return Err(ProviderFailure::InvalidResponse {
                        detail: format!(
                            "tool call at index {} received a delta after completion",
                            delta.index
                        ),
                    });
                }
                if !delta.call_id.is_empty() {
                    if !partial.call_id.is_empty() && partial.call_id != delta.call_id {
                        return Err(ProviderFailure::InvalidResponse {
                            detail: format!(
                                "tool call at index {} changed identity from {} to {}",
                                delta.index, partial.call_id, delta.call_id
                            ),
                        });
                    }
                    partial.call_id = delta.call_id.clone();
                }
                if let Some(name) = &delta.name {
                    partial.name = Some(name.clone());
                }
                partial.arguments.push_str(&delta.arguments_delta);
            }
            ModelEventType::ToolCallComplete => {
                let delta = event.tool_call_optional.as_ref().ok_or_else(|| {
                    ProviderFailure::InvalidResponse {
                        detail: "tool_call_complete carries no tool call".to_string(),
                    }
                })?;
                let partial = self.tool_calls.entry(delta.index).or_default();
                if !delta.call_id.is_empty() {
                    partial.call_id = delta.call_id.clone();
                }
                if let Some(name) = &delta.name {
                    partial.name = Some(name.clone());
                }
                // The complete event may repeat the whole argument JSON. It is
                // used only when no fragment was streamed, so a provider that
                // sends both cannot double the arguments.
                if partial.arguments.trim().is_empty() && !delta.arguments_delta.is_empty() {
                    partial.arguments = delta.arguments_delta.clone();
                }
                partial.complete = true;
                self.finalize_tool_call(delta.index)?;
            }
            ModelEventType::Usage => {
                if let Some(usage) = &event.usage_optional {
                    self.usage = Some(merge_usage(self.usage.take(), usage));
                }
            }
            ModelEventType::Completed => {
                // A normally terminated stream closes every tool call it
                // started. A truncated argument therefore fails here, before
                // anything could execute it.
                if self.terminal.is_none() {
                    let length_finished =
                        event
                            .finish_reason_optional
                            .as_deref()
                            .is_some_and(|reason| {
                                finish_reason_for("", Some(reason)) == FinishReason::Length
                            });
                    for index in self.tool_calls.keys().copied().collect::<Vec<_>>() {
                        if self.completed_tool_calls.contains_key(&index) {
                            continue;
                        }
                        if length_finished {
                            return Err(ProviderFailure::InvalidResponse {
                                detail: format!(
                                    "tool call at index {index} was truncated by the output limit; a partial delta is never executed"
                                ),
                            });
                        }
                        if let Some(partial) = self.tool_calls.get_mut(&index) {
                            partial.complete = true;
                        }
                        self.finalize_tool_call(index)?;
                    }
                }
                if let Some(reason) = &event.finish_reason_optional {
                    self.finish_reason = Some(finish_reason_for("", Some(reason)));
                }
                self.terminal.get_or_insert(Terminal::Completed);
            }
            ModelEventType::Failed => {
                self.terminal = Some(Terminal::Failed(
                    event
                        .error_optional
                        .clone()
                        .unwrap_or_else(|| "provider stream failed".to_string()),
                ));
            }
            ModelEventType::Cancelled => {
                self.terminal = Some(Terminal::Cancelled);
            }
        }
        Ok(())
    }

    fn finalize_tool_call(&mut self, index: usize) -> Result<(), ProviderFailure> {
        let partial =
            self.tool_calls
                .get(&index)
                .ok_or_else(|| ProviderFailure::InvalidResponse {
                    detail: format!("tool call at index {index} completed but was never started"),
                })?;
        if !partial.complete {
            return Err(ProviderFailure::InvalidResponse {
                detail: format!("tool call at index {index} is not complete"),
            });
        }
        let call_id = if partial.call_id.is_empty() {
            return Err(ProviderFailure::InvalidResponse {
                detail: format!("tool call at index {index} has no provider call id"),
            });
        } else {
            partial.call_id.clone()
        };
        let name = partial
            .name
            .clone()
            .ok_or_else(|| ProviderFailure::InvalidResponse {
                detail: format!("tool call at index {index} has no tool name"),
            })?;
        let arguments = parse_tool_arguments(&partial.arguments).map_err(|detail| {
            ProviderFailure::InvalidResponse {
                detail: format!("tool call at index {index}: {detail}"),
            }
        })?;
        self.completed_tool_calls.insert(
            index,
            ResponseBlock::ToolCall {
                call_id,
                name,
                arguments,
            },
        );
        Ok(())
    }

    /// Consume the stream into one normalized response.
    ///
    /// Fails when the stream did not complete, when a tool call never completed,
    /// or when no content was produced. A failed or cancelled stream never
    /// yields a partial response.
    pub fn finish(mut self, latency_ms: u64) -> Result<NormalizedResponse, ProviderFailure> {
        match self.terminal.take() {
            Some(Terminal::Completed) => {}
            Some(Terminal::Failed(detail)) => {
                return Err(ProviderFailure::InvalidResponse { detail });
            }
            Some(Terminal::Cancelled) => return Err(ProviderFailure::Cancelled),
            None => {
                return Err(ProviderFailure::TransportUnknown {
                    detail: "stream ended without a terminal event".to_string(),
                });
            }
        }
        // Every call that started must be complete before anything executes.
        for index in self.tool_calls.keys().copied().collect::<Vec<_>>() {
            if !self.completed_tool_calls.contains_key(&index) {
                return Err(ProviderFailure::InvalidResponse {
                    detail: format!(
                        "tool call at index {index} was truncated; a partial delta is never executed"
                    ),
                });
            }
        }

        let mut blocks = Vec::new();
        if !self.text.is_empty() {
            blocks.push(ResponseBlock::Text {
                text: self.text.clone(),
            });
        }
        blocks.extend(self.completed_tool_calls.into_values());
        if blocks.is_empty() {
            return Err(ProviderFailure::InvalidResponse {
                detail: "stream produced no content blocks".to_string(),
            });
        }

        let usage = match self.usage {
            Some(usage) => usage,
            None => {
                let input = estimate_tokens("");
                let output = estimate_tokens(&self.text);
                TokenUsage {
                    input_tokens: Some(input),
                    output_tokens: Some(output),
                    total_tokens: Some(input + output),
                    source: UsageSource::Estimated,
                }
            }
        };

        Ok(NormalizedResponse {
            request_id: self.request_id,
            provider_request_id: self.provider_request_id,
            provider_profile_id: self.provider_profile_id,
            model_id: self.model_id,
            blocks,
            usage,
            finish_reason: self.finish_reason.unwrap_or(FinishReason::Stop),
            retryable: false,
            latency_ms,
            reasoning_effort: self.reasoning_effort,
        })
    }
}

/// Parse assembled tool arguments. An empty fragment is the empty object.
fn parse_tool_arguments(arguments: &str) -> Result<serde_json::Value, String> {
    if arguments.trim().is_empty() {
        return Ok(serde_json::json!({}));
    }
    serde_json::from_str(arguments)
        .map_err(|error| format!("arguments are not valid JSON: {error}"))
}

/// Merge usage fragments: the later fragment wins per field, and the earlier
/// one fills what it left absent.
fn merge_usage(previous: Option<TokenUsage>, next: &TokenUsage) -> TokenUsage {
    let Some(previous) = previous else {
        return next.clone();
    };
    let input = next.input_tokens.or(previous.input_tokens);
    let output = next.output_tokens.or(previous.output_tokens);
    let total = next
        .total_tokens
        .or(previous.total_tokens)
        .or(match (input, output) {
            (Some(a), Some(b)) => Some(a + b),
            _ => None,
        });
    let source = if previous.source == UsageSource::Reported || next.source == UsageSource::Reported
    {
        UsageSource::Reported
    } else if previous.source == UsageSource::Estimated || next.source == UsageSource::Estimated {
        UsageSource::Estimated
    } else {
        UsageSource::Unavailable
    };
    TokenUsage {
        input_tokens: input,
        output_tokens: output,
        total_tokens: total,
        source,
    }
}

/// A stable fingerprint of one event's content, for duplicate detection.
fn event_fingerprint(event: &ModelEvent) -> u64 {
    let material = serde_json::to_string(event).unwrap_or_default();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in material.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::{
        ModelEvent, ModelEventType, SseDecoder, StreamAccumulator, StreamNormalizer, StreamStep,
        ToolCallDelta,
    };
    use crate::request::ModelRequest;
    use nirman_domain::provider::{
        Capability, CompatibilityMode, NormalizedResponse, Protocol, ProviderProfile,
        RequestSettings, ResponseBlock,
    };

    fn profile(protocol: Protocol) -> ProviderProfile {
        ProviderProfile {
            provider_profile_id: "profile-1".into(),
            display_name: "Provider".into(),
            compatibility_mode: CompatibilityMode::OpenaiCompatible,
            protocol,
            base_url: "https://api.example.test/v1".into(),
            api_key_secret_ref: "keyring:provider/p1".into(),
            custom_headers_secret_refs: Vec::new(),
            model_id: "model-1".into(),
            vision_model_id: None,
            reasoning_model_id: None,
            organization_id: None,
            project_id: None,
            capabilities: vec![Capability::Text, Capability::ToolCalling],
            capability_overrides: Vec::new(),
            attention_capabilities: Default::default(),
            reasoning_capability_profile: Default::default(),
            default_reasoning_effort: nirman_domain::provider::ReasoningEffort::Normal,
            request_settings: RequestSettings::default(),
            privacy_policy: None,
            network_policy: None,
            enabled: true,
            status: nirman_domain::provider::ProviderStatus::Configured,
            last_connection_test: None,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            provider_circuit_state: nirman_domain::provider::CircuitState::Closed,
        }
    }

    fn request() -> ModelRequest {
        ModelRequest::text("req-1", "task-1", "worker-1", "hello")
    }

    fn normalize(protocol: Protocol, chunks: &[&str]) -> Vec<ModelEvent> {
        let profile = profile(protocol);
        let mut normalizer = StreamNormalizer::new(&profile, "req-1", "2026-01-01T00:00:00Z");
        let mut events = Vec::new();
        for chunk in chunks {
            events.extend(normalizer.push_chunk(chunk).expect("normalize chunk"));
        }
        events.extend(normalizer.finish().expect("finish"));
        events
    }

    fn accumulate(events: Vec<ModelEvent>) -> Result<NormalizedResponse, String> {
        let profile = profile(Protocol::ChatCompletions);
        let mut accumulator = StreamAccumulator::new(&request(), &profile);
        for event in events {
            accumulator
                .observe(event)
                .map_err(|failure| failure.to_string())?;
        }
        accumulator
            .finish(12)
            .map_err(|failure| failure.to_string())
    }

    #[test]
    fn the_decoder_reassembles_frames_split_anywhere() {
        let mut decoder = SseDecoder::new();
        assert!(decoder.push("data: {\"a\"").is_empty());
        let frames = decoder.push(":1}\r\n\r\ndata: second\n\n");
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].data, "{\"a\":1}");
        assert_eq!(frames[1].data, "second");
    }

    #[test]
    fn multiline_data_and_comments_are_handled() {
        let mut decoder = SseDecoder::new();
        let frames =
            decoder.push(": keep-alive\nevent: message\ndata: line one\ndata: line two\n\n");
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].event.as_deref(), Some("message"));
        assert_eq!(frames[0].data, "line one\nline two");
    }

    #[test]
    fn a_chat_stream_normalizes_text_and_usage() {
        let events = normalize(
            Protocol::ChatCompletions,
            &[
                "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Hel\"}}]}\n\n",
                "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"lo\"}}]}\n\n",
                "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
                "data: {\"id\":\"chat-1\",\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":2}}\n\n",
                "data: [DONE]\n\n",
            ],
        );
        assert_eq!(events[0].event_type, ModelEventType::Started);
        let types: Vec<_> = events.iter().map(|event| event.event_type).collect();
        assert!(types.contains(&ModelEventType::TextDelta));
        assert!(types.contains(&ModelEventType::Completed));
        assert!(types.contains(&ModelEventType::Usage));
        assert_eq!(
            events[0].request_id_from_provider_optional.as_deref(),
            Some("chat-1")
        );
        let response = accumulate(events).expect("complete response");
        assert_eq!(response.text(), "Hello");
        assert_eq!(response.usage.input_tokens, Some(10));
        assert_eq!(response.usage.output_tokens, Some(2));
    }

    #[test]
    fn fragmented_tool_arguments_assemble_into_one_complete_call() {
        let events = normalize(
            Protocol::ChatCompletions,
            &[
                "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call-1\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"pa\"}}]}}]}\n\n",
                "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"th\\\":\\\"a.rs\\\"}\"}}]}}]}\n\n",
                "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
                "data: [DONE]\n\n",
            ],
        );
        let response = accumulate(events).expect("complete response");
        assert_eq!(
            response.blocks,
            vec![ResponseBlock::ToolCall {
                call_id: "call-1".into(),
                name: "read_file".into(),
                arguments: serde_json::json!({ "path": "a.rs" }),
            }]
        );
    }

    #[test]
    fn a_truncated_tool_call_never_becomes_an_executable_block() {
        let events = normalize(
            Protocol::ChatCompletions,
            &[
                "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call-1\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"pa\"}}]}}]}\n\n",
                "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
            ],
        );
        let error = accumulate(events).expect_err("a partial call must not execute");
        assert!(error.contains("truncated"), "{error}");
    }

    #[test]
    fn a_replayed_event_is_ignored_and_a_conflicting_duplicate_is_rejected() {
        let profile = profile(Protocol::ChatCompletions);
        let mut accumulator = StreamAccumulator::new(&request(), &profile);
        let mut event = ModelEvent::new(
            "req-1",
            0,
            ModelEventType::TextDelta,
            None,
            "2026-01-01T00:00:00Z",
        );
        event.content_optional = Some(serde_json::json!("hello"));
        assert_eq!(accumulator.observe(event.clone()), Ok(StreamStep::Recorded));
        assert_eq!(
            accumulator.observe(event.clone()),
            Ok(StreamStep::DuplicateIgnored)
        );
        let mut conflicting = event;
        conflicting.content_optional = Some(serde_json::json!("different"));
        let error = accumulator
            .observe(conflicting)
            .expect_err("conflicting duplicate");
        assert!(
            error.to_string().contains("conflicting duplicate"),
            "{error}"
        );
    }

    #[test]
    fn a_sequence_gap_freezes_the_stream() {
        let profile = profile(Protocol::ChatCompletions);
        let mut accumulator = StreamAccumulator::new(&request(), &profile);
        let mut event = ModelEvent::new(
            "req-1",
            3,
            ModelEventType::TextDelta,
            None,
            "2026-01-01T00:00:00Z",
        );
        event.content_optional = Some(serde_json::json!("late"));
        let error = accumulator.observe(event).expect_err("gap");
        assert!(error.to_string().contains("sequence gap"), "{error}");
    }

    #[test]
    fn a_disconnected_stream_yields_no_partial_response() {
        let events = normalize(
            Protocol::ChatCompletions,
            &[
                "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"half\"}}]}\n\n",
            ],
        );
        let profile = profile(Protocol::ChatCompletions);
        let mut accumulator = StreamAccumulator::new(&request(), &profile);
        for event in events {
            accumulator.observe(event).expect("record");
        }
        let error = accumulator.finish(1).expect_err("no terminal event");
        assert!(matches!(
            error,
            nirman_domain::provider::ProviderFailure::TransportUnknown { .. }
        ));
    }

    #[test]
    fn a_messages_stream_normalizes_tool_use_and_never_retains_thinking() {
        let events = normalize(
            Protocol::Messages,
            &[
                "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg-1\",\"usage\":{\"input_tokens\":7,\"output_tokens\":1}}}\n\n",
                "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"secret\"}}\n\n",
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"secret chain of thought\"}}\n\n",
                "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"tool-1\",\"name\":\"read_file\"}}\n\n",
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\"}}\n\n",
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"a.rs\\\"}\"}}\n\n",
                "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
                "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":9}}\n\n",
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
            ],
        );
        let reasoning: Vec<_> = events
            .iter()
            .filter(|event| event.event_type == ModelEventType::ReasoningDelta)
            .collect();
        assert_eq!(reasoning.len(), 1);
        assert!(
            reasoning[0].content_optional.is_none(),
            "private reasoning is never carried"
        );
        assert!(
            !serde_json::to_string(&events)
                .expect("serialize")
                .contains("secret chain of thought")
        );
        let response = accumulate(events).expect("complete response");
        assert_eq!(
            response.blocks,
            vec![ResponseBlock::ToolCall {
                call_id: "tool-1".into(),
                name: "read_file".into(),
                arguments: serde_json::json!({ "path": "a.rs" }),
            }]
        );
    }

    #[test]
    fn a_responses_stream_normalizes_output_items() {
        let events = normalize(
            Protocol::Responses,
            &[
                "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp-1\",\"status\":\"in_progress\"}}\n\n",
                "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"output_index\":0,\"delta\":\"Hi \"}\n\n",
                "event: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":1,\"item\":{\"type\":\"function_call\",\"call_id\":\"call-9\",\"name\":\"read_file\"}}\n\n",
                "event: response.function_call_arguments.delta\ndata: {\"type\":\"response.function_call_arguments.delta\",\"output_index\":1,\"delta\":\"{\\\"path\\\":\\\"b.rs\\\"}\"}\n\n",
                "event: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":1,\"item\":{\"type\":\"function_call\",\"call_id\":\"call-9\",\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\\\"b.rs\\\"}\"}}\n\n",
                "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp-1\",\"status\":\"completed\",\"usage\":{\"input_tokens\":5,\"output_tokens\":6}}}\n\n",
            ],
        );
        let response = accumulate(events).expect("complete response");
        assert_eq!(response.text(), "Hi ");
        assert_eq!(
            response.blocks[1],
            ResponseBlock::ToolCall {
                call_id: "call-9".into(),
                name: "read_file".into(),
                arguments: serde_json::json!({ "path": "b.rs" }),
            },
            "the complete event's arguments are not appended to the streamed fragments"
        );
        assert_eq!(response.usage.input_tokens, Some(5));
    }

    #[test]
    fn a_failed_stream_is_never_a_response() {
        let events = normalize(
            Protocol::ChatCompletions,
            &[
                "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"partial\"}}]}\n\n",
                "data: {\"error\":{\"message\":\"overloaded\",\"type\":\"server_error\"}}\n\n",
            ],
        );
        let error = accumulate(events).expect_err("failed stream");
        assert!(error.contains("overloaded"), "{error}");
    }

    #[test]
    fn a_tool_delta_after_completion_is_rejected() {
        let profile = profile(Protocol::ChatCompletions);
        let mut accumulator = StreamAccumulator::new(&request(), &profile);
        let complete = ModelEvent {
            request_id: "req-1".into(),
            sequence: 0,
            event_type: ModelEventType::ToolCallComplete,
            provider_event_type_optional: None,
            content_optional: None,
            tool_call_optional: Some(ToolCallDelta {
                index: 0,
                call_id: "call-1".into(),
                name: Some("read_file".into()),
                arguments_delta: "{\"path\":\"a.rs\"}".into(),
            }),
            usage_optional: None,
            finish_reason_optional: None,
            request_id_from_provider_optional: None,
            error_optional: None,
            created_at: "2026-01-01T00:00:00Z".into(),
        };
        accumulator.observe(complete).expect("complete");
        let late = ModelEvent {
            request_id: "req-1".into(),
            sequence: 1,
            event_type: ModelEventType::ToolCallDelta,
            provider_event_type_optional: None,
            content_optional: None,
            tool_call_optional: Some(ToolCallDelta {
                index: 0,
                call_id: String::new(),
                name: None,
                arguments_delta: "more".into(),
            }),
            usage_optional: None,
            finish_reason_optional: None,
            request_id_from_provider_optional: None,
            error_optional: None,
            created_at: "2026-01-01T00:00:00Z".into(),
        };
        let error = accumulator.observe(late).expect_err("delta after complete");
        assert!(error.to_string().contains("after completion"), "{error}");
    }
}
