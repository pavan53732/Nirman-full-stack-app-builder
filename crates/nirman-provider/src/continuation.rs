//! Continuation and the long-horizon compaction handoff (TA §24.6, §24.7;
//! BS §53.3).
//!
//! Two provider-boundary responsibilities live here:
//!
//! - **Continuation.** After a response that asks for tools, the next request
//!   must carry the assistant turn and every tool result associated with its
//!   call id, in a protocol-neutral shape the normalizer can serialize for all
//!   three protocol families. A result is never attached to a different call.
//! - **Compaction handoff.** When a provider rejects a request for exceeding
//!   its context capacity, the provider layer reports a typed overflow and
//!   can prepare a reduced request for the context planner. Reduction never
//!   touches system instructions, tools, the response schema, or the first and
//!   most recent turns, and it never separates a tool call from its results.
//!   Everything omitted is reported; nothing silently disappears.

use crate::normalize::estimate_tokens;
use crate::recovery::is_context_overflow;
use crate::request::ModelRequest;
use nirman_domain::provider::{NormalizedResponse, ProviderFailure, ResponseBlock};

/// One tool result fed back to the model on the next turn.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolResultMessage {
    /// The call being answered.
    pub call_id: String,
    /// The result payload.
    pub content: serde_json::Value,
    /// Whether the tool reported an error.
    pub is_error: bool,
}

impl ToolResultMessage {
    /// A successful result.
    pub fn success(call_id: impl Into<String>, content: serde_json::Value) -> Self {
        Self {
            call_id: call_id.into(),
            content,
            is_error: false,
        }
    }

    /// A failed result.
    pub fn error(call_id: impl Into<String>, content: serde_json::Value) -> Self {
        Self {
            call_id: call_id.into(),
            content,
            is_error: true,
        }
    }
}

/// The assistant turn of a normalized response, in the protocol-neutral shape
/// `buildBody` translates for every protocol family.
fn assistant_turn(response: &NormalizedResponse) -> Option<serde_json::Value> {
    let text: String = response.text();
    let tool_calls: Vec<serde_json::Value> = response
        .blocks
        .iter()
        .filter_map(|block| match block {
            ResponseBlock::ToolCall {
                call_id,
                name,
                arguments,
            } => Some(serde_json::json!({
                "id": call_id,
                "type": "function",
                "function": {
                    "name": name,
                    "arguments": arguments.to_string(),
                },
            })),
            _ => None,
        })
        .collect();
    if text.is_empty() && tool_calls.is_empty() {
        return None;
    }
    let mut turn = serde_json::json!({ "role": "assistant" });
    if !text.is_empty() {
        turn["content"] = serde_json::json!(text);
    }
    if !tool_calls.is_empty() {
        turn["tool_calls"] = serde_json::Value::Array(tool_calls);
    }
    Some(turn)
}

/// Build the next request after a response that may have asked for tools.
///
/// The new request keeps every setting of `prior` and only replaces the
/// identity and the conversation suffix, so tools, schema, reasoning settings,
/// context references, and privacy labels carry over unchanged. The caller
/// supplies `next_request_id` because a continuation is a new provider request
/// with its own identity and effect record (TA §24.6).
pub fn continuation_request(
    prior: &ModelRequest,
    next_request_id: &str,
    response: &NormalizedResponse,
    tool_results: &[ToolResultMessage],
) -> ModelRequest {
    let mut next = prior.clone();
    next.request_id = next_request_id.to_string();
    if let Some(turn) = assistant_turn(response) {
        next.messages_or_input_items.push(turn);
    }
    for result in tool_results {
        next.messages_or_input_items.push(serde_json::json!({
            "role": "tool",
            "tool_call_id": result.call_id,
            "content": result.content.to_string(),
            "is_error": result.is_error,
        }));
    }
    next
}

/// Whether a response still owes tool results before the next request.
pub fn pending_tool_calls(response: &NormalizedResponse) -> Vec<String> {
    response
        .blocks
        .iter()
        .filter_map(|block| match block {
            ResponseBlock::ToolCall { call_id, .. } => Some(call_id.clone()),
            _ => None,
        })
        .collect()
}

/// Tool calls whose result was not supplied.
pub fn unanswered_tool_calls(
    response: &NormalizedResponse,
    tool_results: &[ToolResultMessage],
) -> Vec<String> {
    pending_tool_calls(response)
        .into_iter()
        .filter(|call_id| !tool_results.iter().any(|result| &result.call_id == call_id))
        .collect()
}

/// A provider rejection caused by context capacity rather than by a malformed
/// request (TA §24.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextOverflow {
    /// The redacted provider detail.
    pub detail: String,
}

/// Recognize a context-overflow rejection.
pub fn context_overflow(failure: &ProviderFailure) -> Option<ContextOverflow> {
    is_context_overflow(failure).then(|| ContextOverflow {
        detail: failure.detail(),
    })
}

/// Why one message was omitted by the compaction handoff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OmissionReason {
    /// It is historical context between the retained anchor and the recent
    /// tail.
    History,
}

/// One omitted message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OmittedMessage {
    /// Its position in the original conversation list.
    pub index: usize,
    /// Its role, when it declared one.
    pub role: String,
    /// Why it was omitted.
    pub reason: OmissionReason,
}

/// A request reduced for the context planner, with everything omitted
/// reported.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactionHandoff {
    /// The reduced request. Its instructions, tools, schema, settings, and
    /// identity are unchanged.
    pub request: ModelRequest,
    /// The omitted messages, in original order.
    pub omitted: Vec<OmittedMessage>,
    /// Estimated tokens before the reduction.
    pub tokens_before: u64,
    /// Estimated tokens after the reduction.
    pub tokens_after: u64,
}

impl CompactionHandoff {
    /// Whether the reduction changed anything.
    pub fn changed(&self) -> bool {
        !self.omitted.is_empty()
    }
}

fn message_role(message: &serde_json::Value) -> String {
    message
        .get("role")
        .and_then(|value| value.as_str())
        .or_else(|| message.get("type").and_then(|value| value.as_str()))
        .unwrap_or_default()
        .to_string()
}

fn is_tool_message(message: &serde_json::Value) -> bool {
    message_role(message) == "tool"
}

fn has_tool_calls(message: &serde_json::Value) -> bool {
    message
        .get("tool_calls")
        .and_then(|value| value.as_array())
        .is_some_and(|calls| !calls.is_empty())
}

fn estimated_tokens(request: &ModelRequest) -> u64 {
    let material = serde_json::to_string(&request.messages_or_input_items).unwrap_or_default();
    estimate_tokens(&material)
}

/// Prepare a reduced copy of a request that overflowed the provider context.
///
/// The first message (the originating instruction) and the last
/// `keep_recent_messages` messages (at least one) are always retained. Only
/// the contiguous middle is omitted, and the cut points move outward until no
/// tool result is separated from its call. System instructions, tools, the
/// response schema, modalities, context references, and every setting are
/// untouched.
///
/// This is a handoff, not a decision: the context planner owns whether the
/// reduction is sufficient (TA §59.6), and a request that still overflows is
/// reported, never silently truncated.
pub fn compaction_handoff(
    request: &ModelRequest,
    keep_recent_messages: usize,
) -> CompactionHandoff {
    let messages = &request.messages_or_input_items;
    let tokens_before = estimated_tokens(request);
    let keep_recent = keep_recent_messages.max(1);
    if messages.len() <= keep_recent + 1 {
        return CompactionHandoff {
            request: request.clone(),
            omitted: Vec::new(),
            tokens_before,
            tokens_after: tokens_before,
        };
    }
    let mut head_end = 1;
    let mut tail_start = messages.len() - keep_recent;

    // Never begin the retained tail on a tool result: its call would be gone.
    while tail_start > head_end && is_tool_message(&messages[tail_start]) {
        tail_start -= 1;
    }
    // Never end the retained head on a tool-call turn whose results follow.
    while head_end < tail_start && has_tool_calls(&messages[head_end - 1]) {
        head_end += 1;
    }
    if head_end >= tail_start {
        return CompactionHandoff {
            request: request.clone(),
            omitted: Vec::new(),
            tokens_before,
            tokens_after: tokens_before,
        };
    }

    let omitted: Vec<OmittedMessage> = (head_end..tail_start)
        .map(|index| OmittedMessage {
            index,
            role: message_role(&messages[index]),
            reason: OmissionReason::History,
        })
        .collect();
    let mut reduced = request.clone();
    reduced.messages_or_input_items = messages[..head_end]
        .iter()
        .chain(messages[tail_start..].iter())
        .cloned()
        .collect();
    let tokens_after = estimated_tokens(&reduced);
    CompactionHandoff {
        request: reduced,
        omitted,
        tokens_before,
        tokens_after,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        OmissionReason, ToolResultMessage, compaction_handoff, context_overflow,
        continuation_request, unanswered_tool_calls,
    };
    use crate::request::ModelRequest;
    use nirman_domain::provider::{
        FinishReason, NormalizedResponse, ProviderFailure, ResponseBlock, TokenUsage,
    };
    fn response() -> NormalizedResponse {
        NormalizedResponse {
            request_id: "req-1".into(),
            provider_request_id: Some("provider-1".into()),
            provider_profile_id: "profile-1".into(),
            model_id: "model-1".into(),
            blocks: vec![
                ResponseBlock::Text {
                    text: "reading".into(),
                },
                ResponseBlock::ToolCall {
                    call_id: "call-1".into(),
                    name: "read_file".into(),
                    arguments: serde_json::json!({ "path": "a.rs" }),
                },
            ],
            usage: TokenUsage::reported(10, 2),
            finish_reason: FinishReason::ToolCalls,
            retryable: false,
            latency_ms: 1,
            reasoning_effort: None,
        }
    }

    #[test]
    fn a_continuation_carries_the_assistant_turn_and_its_results() {
        let prior = ModelRequest::text("req-1", "task-1", "worker-1", "read a.rs");
        let next = continuation_request(
            &prior,
            "req-2",
            &response(),
            &[ToolResultMessage::success(
                "call-1",
                serde_json::json!({ "content": "fn main() {}" }),
            )],
        );
        assert_eq!(next.request_id, "req-2");
        assert_eq!(next.task_id, "task-1");
        let assistant = &next.messages_or_input_items[1];
        assert_eq!(assistant["role"], "assistant");
        assert_eq!(assistant["tool_calls"][0]["id"], "call-1");
        assert_eq!(assistant["tool_calls"][0]["function"]["name"], "read_file");
        let tool = &next.messages_or_input_items[2];
        assert_eq!(tool["role"], "tool");
        assert_eq!(tool["tool_call_id"], "call-1");
        assert!(unanswered_tool_calls(&response(), &[]).contains(&"call-1".to_string()));
    }

    #[test]
    fn an_unanswered_call_is_reported_not_invented() {
        let results = [ToolResultMessage::error(
            "call-1",
            serde_json::json!({ "error": "missing" }),
        )];
        assert!(unanswered_tool_calls(&response(), &results).is_empty());
        assert_eq!(
            unanswered_tool_calls(&response(), &[]),
            vec!["call-1".to_string()]
        );
    }

    #[test]
    fn compaction_keeps_the_anchor_and_the_recent_tail() {
        let mut request = ModelRequest::text("req-1", "task-1", "worker-1", "original goal");
        for index in 0..8 {
            request.messages_or_input_items.push(serde_json::json!({
                "role": if index % 2 == 0 { "assistant" } else { "user" },
                "content": format!("turn {index}"),
            }));
        }
        let handoff = compaction_handoff(&request, 3);
        assert!(handoff.changed());
        assert_eq!(
            handoff.request.messages_or_input_items[0]["content"],
            "original goal"
        );
        assert_eq!(handoff.request.messages_or_input_items.len(), 1 + 3);
        assert_eq!(handoff.omitted.len(), 5);
        assert_eq!(handoff.omitted[0].reason, OmissionReason::History);
        assert!(handoff.tokens_after <= handoff.tokens_before);
        assert_eq!(
            handoff.request.system_instructions,
            request.system_instructions
        );
        assert_eq!(handoff.request.tools, request.tools);
    }

    #[test]
    fn compaction_never_separates_a_tool_call_from_its_result() {
        let mut request = ModelRequest::text("req-1", "task-1", "worker-1", "goal");
        request.messages_or_input_items.push(serde_json::json!({
            "role": "assistant",
            "content": "",
            "tool_calls": [{ "id": "call-1", "type": "function", "function": { "name": "read", "arguments": "{}" } }],
        }));
        request.messages_or_input_items.push(serde_json::json!({
            "role": "tool",
            "tool_call_id": "call-1",
            "content": "result",
        }));
        request.messages_or_input_items.push(serde_json::json!({
            "role": "user",
            "content": "next",
        }));
        request.messages_or_input_items.push(serde_json::json!({
            "role": "assistant",
            "content": "done",
        }));

        // A keep of three would otherwise start the retained tail on the tool
        // result, whose call is in the omitted region.
        let handoff = compaction_handoff(&request, 3);
        let roles: Vec<_> = handoff
            .request
            .messages_or_input_items
            .iter()
            .map(|message| message["role"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            roles,
            vec!["user", "assistant", "tool", "user", "assistant"]
        );
        assert!(!handoff.changed());

        // A smaller keep omits the call and its result together, never one.
        let handoff = compaction_handoff(&request, 2);
        let roles: Vec<_> = handoff
            .request
            .messages_or_input_items
            .iter()
            .map(|message| message["role"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(roles, vec!["user", "user", "assistant"]);
        let omitted: Vec<_> = handoff
            .omitted
            .iter()
            .map(|message| message.role.as_str())
            .collect();
        assert_eq!(omitted, vec!["assistant", "tool"]);
    }

    #[test]
    fn a_short_conversation_is_unchanged() {
        let request = ModelRequest::text("req-1", "task-1", "worker-1", "hello");
        let handoff = compaction_handoff(&request, 10);
        assert!(!handoff.changed());
        assert_eq!(handoff.request, request);
    }

    #[test]
    fn only_a_context_overflow_is_a_compaction_signal() {
        let overflow = ProviderFailure::InvalidResponse {
            detail: "context_length_exceeded".into(),
        };
        assert!(context_overflow(&overflow).is_some());
        let malformed = ProviderFailure::InvalidResponse {
            detail: "not JSON".into(),
        };
        assert!(context_overflow(&malformed).is_none());
    }
}
