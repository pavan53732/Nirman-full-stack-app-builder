//! Protocol normalization (TA §48.2): chat completions, responses, and messages
//! collapse into one `NormalizedResponse`.

use crate::request::ModelRequest;
use nirman_domain::provider::{
    FinishReason, NormalizedResponse, ProviderFailure, ProviderProfile, ReasoningEffort,
    ReasoningEffortOutcome, ResponseBlock, TokenUsage, UsageSource,
};

/// Wire field names of an image content block.
///
/// The three protocol families spell the same concept differently
/// (`media_type` versus `mime_type`, `data` versus `data_base64` versus
/// `result`), so the names live here instead of as magic strings in the
/// normalizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageBlockField {
    /// The `type` discriminator.
    Type,
    /// The OpenAI image-url part object.
    ImageUrl,
    /// The Anthropic image source object.
    Source,
    /// The media type.
    MediaType,
    /// The alternate media type spelling.
    MimeType,
    /// Inline base64 bytes.
    Data,
    /// The alternate inline base64 spelling.
    DataBase64,
    /// A tool result's inline payload.
    Result,
    /// A URL reference.
    Url,
}

impl ImageBlockField {
    /// The wire name of the field.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Type => "type",
            Self::ImageUrl => "image_url",
            Self::Source => "source",
            Self::MediaType => "media_type",
            Self::MimeType => "mime_type",
            Self::Data => "data",
            Self::DataBase64 => "data_base64",
            Self::Result => "result",
            Self::Url => "url",
        }
    }
}

/// The `type` value that marks an image block.
pub const IMAGE_BLOCK_KIND: &str = "image";
/// The `type` value that marks an OpenAI image-url part.
pub const IMAGE_URL_PART_KIND: &str = "image_url";
/// The source `type` value for a URL image.
pub const IMAGE_SOURCE_URL_KIND: &str = "url";
/// The media type used when a part declares none.
pub const DEFAULT_IMAGE_MEDIA_TYPE: &str = "application/octet-stream";

/// The request path appended to the profile base URL for its protocol.
pub fn endpoint(profile: &ProviderProfile) -> &'static str {
    use nirman_domain::provider::Protocol;
    match profile.protocol {
        Protocol::ChatCompletions => "/chat/completions",
        Protocol::Responses => "/responses",
        Protocol::Messages => "/messages",
        Protocol::Custom => "/",
    }
}

/// A deliberately coarse token estimate, used only when the provider reports no
/// usage at all. It is marked `Estimated` so it can never be mistaken for a
/// provider-reported measurement.
pub fn estimate_tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(4)
}

/// The canonical effort ordering, from least to most effortful.
const EFFORT_ORDER: [ReasoningEffort; 4] = [
    ReasoningEffort::Normal,
    ReasoningEffort::Extended,
    ReasoningEffort::Deep,
    ReasoningEffort::Exhaustive,
];

fn effort_rank(effort: ReasoningEffort) -> usize {
    EFFORT_ORDER
        .iter()
        .position(|candidate| *candidate == effort)
        .unwrap_or_default()
}

/// Merge `extra` into `base`: objects merge key by key, anything else replaces.
fn merge_provider_parameters(base: &mut serde_json::Value, extra: &serde_json::Value) {
    match (base, extra) {
        (serde_json::Value::Object(base), serde_json::Value::Object(extra)) => {
            for (key, value) in extra {
                merge_provider_parameters(
                    base.entry(key.clone()).or_insert(serde_json::Value::Null),
                    value,
                );
            }
        }
        (base, extra) => *base = extra.clone(),
    }
}

/// Resolve the requested reasoning effort against the profile's declared
/// capability and map it to provider parameters (BS §8.2, TA §24.4).
///
/// A provider that cannot represent the requested effort is never asked to
/// pretend it did: the runtime downgrades to the highest supported level below
/// the request (or the lowest supported level when the request is below all of
/// them) and records the constraint. The granted level is then mapped through
/// the profile's `effortParameterMapping`, refined by any
/// `providerNativeParameters` the request carries. The outcome is returned in
/// the normalized response metadata so the mapping is always recorded.
pub fn resolve_reasoning_effort(
    profile: &ProviderProfile,
    request: &ModelRequest,
) -> Option<ReasoningEffortOutcome> {
    let settings = request.reasoning_settings.as_ref()?;
    let requested = settings.effort_level;
    let reasoning = &profile.reasoning_capability_profile;
    let supported = &reasoning.supported_effort_levels;

    let (granted, mut constraint) = if supported.is_empty() {
        (
            requested,
            Some("provider profile declares no supported reasoning effort levels".to_string()),
        )
    } else if supported.contains(&requested) {
        (requested, None)
    } else if let Some(granted) = supported
        .iter()
        .copied()
        .filter(|effort| effort_rank(*effort) < effort_rank(requested))
        .max_by_key(|effort| effort_rank(*effort))
    {
        (
            granted,
            Some(format!(
                "requested effort {requested:?} is not supported; downgraded to {granted:?}"
            )),
        )
    } else {
        let granted = supported
            .iter()
            .copied()
            .min_by_key(|effort| effort_rank(*effort))
            .expect("supported effort levels are non-empty");
        (
            granted,
            Some(format!(
                "requested effort {requested:?} is below every supported level; raised to {granted:?}"
            )),
        )
    };

    let mut provider_parameters = reasoning
        .effort_parameter_mapping
        .iter()
        .find(|mapping| mapping.effort_level == granted)
        .map(|mapping| mapping.provider_parameters.clone())
        .unwrap_or_else(|| {
            constraint.get_or_insert_with(|| {
                format!("provider profile declares no parameter mapping for {granted:?}")
            });
            serde_json::Value::Null
        });
    if let Some(native) = &settings.provider_native_parameters {
        merge_provider_parameters(&mut provider_parameters, native);
    }

    Some(ReasoningEffortOutcome {
        requested_effort: requested,
        granted_effort: granted,
        constraint,
        provider_parameters,
    })
}

/// Apply the resolved reasoning parameters to a protocol request body.
///
/// Object parameters are merged into the body's top level; a non-object
/// parameter value is carried under `reasoning`.
fn apply_reasoning_effort(
    profile: &ProviderProfile,
    request: &ModelRequest,
    body: &mut serde_json::Value,
) {
    let Some(outcome) = resolve_reasoning_effort(profile, request) else {
        return;
    };
    match outcome.provider_parameters {
        serde_json::Value::Null => {}
        serde_json::Value::Object(parameters) => {
            if let Some(body) = body.as_object_mut() {
                for (key, value) in parameters {
                    body.insert(key, value);
                }
            }
        }
        other => body["reasoning"] = other,
    }
}

fn tool_name(tool: &serde_json::Value) -> &str {
    tool.get("name")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
}

fn tool_description(tool: &serde_json::Value) -> Option<&str> {
    tool.get("description").and_then(|v| v.as_str())
}

fn tool_parameters(tool: &serde_json::Value) -> serde_json::Value {
    tool.get("parameters")
        .or_else(|| tool.get("input_schema"))
        .cloned()
        .unwrap_or_else(|| serde_json::json!({ "type": "object" }))
}

/// Tools in the OpenAI Chat Completions shape.
fn chat_tools(tools: &[serde_json::Value]) -> Vec<serde_json::Value> {
    tools
        .iter()
        .map(|tool| {
            if tool.get("function").is_some() {
                tool.clone()
            } else {
                serde_json::json!({ "type": "function", "function": tool })
            }
        })
        .collect()
}

/// Tools in the OpenAI Responses shape: the function fields are flattened.
fn responses_tools(tools: &[serde_json::Value]) -> Vec<serde_json::Value> {
    tools
        .iter()
        .map(|tool| {
            if tool.get("type").is_some() && tool.get("function").is_none() {
                return tool.clone();
            }
            let source = tool.get("function").unwrap_or(tool);
            let mut translated = serde_json::json!({
                "type": "function",
                "name": tool_name(source),
                "parameters": tool_parameters(source),
            });
            if let Some(description) = tool_description(source) {
                translated["description"] = serde_json::json!(description);
            }
            translated
        })
        .collect()
}

/// Tools in the Anthropic Messages shape: `input_schema` instead of
/// `parameters`.
fn messages_tools(tools: &[serde_json::Value]) -> Vec<serde_json::Value> {
    tools
        .iter()
        .map(|tool| {
            if tool.get("input_schema").is_some() {
                return tool.clone();
            }
            let source = tool.get("function").unwrap_or(tool);
            let mut translated = serde_json::json!({
                "name": tool_name(source),
                "input_schema": tool_parameters(source),
            });
            if let Some(description) = tool_description(source) {
                translated["description"] = serde_json::json!(description);
            }
            translated
        })
        .collect()
}

fn parse_arguments(arguments: &serde_json::Value) -> serde_json::Value {
    match arguments {
        serde_json::Value::String(raw) => {
            serde_json::from_str(raw).unwrap_or_else(|_| serde_json::json!({ "raw": raw }))
        }
        other => other.clone(),
    }
}

/// Arguments of a returned tool call in any shape a provider family uses: a
/// JSON string (Chat Completions and Responses) or an already-parsed object.
///
/// A non-string value is preserved, never replaced with an empty object, and a
/// string that is not valid JSON is a typed failure rather than a silent loss.
fn tool_call_arguments(
    arguments: Option<&serde_json::Value>,
) -> Result<serde_json::Value, ProviderFailure> {
    match arguments {
        Some(serde_json::Value::String(raw)) => {
            serde_json::from_str(raw).map_err(|_| invalid("tool call arguments are not valid JSON"))
        }
        Some(other) => Ok(other.clone()),
        None => Ok(serde_json::json!({})),
    }
}

fn content_text(content: &serde_json::Value) -> serde_json::Value {
    match content {
        serde_json::Value::String(text) => serde_json::json!(text),
        other => other.clone(),
    }
}

/// One OpenAI-style user part as an Anthropic content block.
fn messages_part(part: &serde_json::Value) -> serde_json::Value {
    match part
        .get(ImageBlockField::Type.as_str())
        .and_then(|v| v.as_str())
    {
        Some(kind) if kind == IMAGE_URL_PART_KIND => {
            let url = part
                .get(ImageBlockField::ImageUrl.as_str())
                .and_then(|v| v.get(ImageBlockField::Url.as_str()).or(Some(v)))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            serde_json::json!({
                (ImageBlockField::Type.as_str()): IMAGE_BLOCK_KIND,
                (ImageBlockField::Source.as_str()): {
                    (ImageBlockField::Type.as_str()): IMAGE_SOURCE_URL_KIND,
                    (ImageBlockField::Url.as_str()): url,
                }
            })
        }
        _ => part.clone(),
    }
}

fn is_tool_result_message(message: &serde_json::Value) -> bool {
    message.get("role").and_then(|v| v.as_str()) == Some("user")
        && message
            .get("content")
            .and_then(|v| v.as_array())
            .is_some_and(|blocks| {
                !blocks.is_empty()
                    && blocks.iter().all(|block| {
                        block.get("type").and_then(|v| v.as_str()) == Some("tool_result")
                    })
            })
}

/// The text of a system message, whether its content is a string or a list of
/// text parts.
fn system_message_text(content: Option<&serde_json::Value>) -> String {
    match content {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Array(parts)) => parts
            .iter()
            .filter_map(|part| part.get("text").and_then(|value| value.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// OpenAI-style turns translated to Anthropic Messages turns, returning the
/// turns and the text of every system message.
///
/// Messages has no system role: the text is carried as the top-level `system`
/// parameter (BS §8.2), so a system turn is moved, never dropped.
fn messages_turns(items: &[serde_json::Value]) -> (Vec<serde_json::Value>, Vec<String>) {
    let mut turns: Vec<serde_json::Value> = Vec::new();
    let mut system: Vec<String> = Vec::new();
    for item in items {
        let role = item.get("role").and_then(|v| v.as_str()).unwrap_or("user");
        match role {
            "system" => {
                let text = system_message_text(item.get("content"));
                if !text.is_empty() {
                    system.push(text);
                }
            }
            "tool" => {
                let block = serde_json::json!({
                    "type": "tool_result",
                    "tool_use_id": item.get("tool_call_id").and_then(|v| v.as_str()).unwrap_or_default(),
                    "content": content_text(item.get("content").unwrap_or(&serde_json::Value::Null)),
                });
                match turns.last_mut() {
                    Some(message) if is_tool_result_message(message) => {
                        message["content"]
                            .as_array_mut()
                            .expect("tool result array")
                            .push(block);
                    }
                    _ => turns.push(serde_json::json!({ "role": "user", "content": [block] })),
                }
            }
            "assistant" => {
                let mut blocks = Vec::new();
                match item.get("content") {
                    Some(serde_json::Value::String(text)) if !text.is_empty() => {
                        blocks.push(serde_json::json!({ "type": "text", "text": text }));
                    }
                    Some(serde_json::Value::Array(parts)) => blocks.extend(parts.iter().cloned()),
                    _ => {}
                }
                if let Some(calls) = item.get("tool_calls").and_then(|v| v.as_array()) {
                    for call in calls {
                        let function = call.get("function").unwrap_or(call);
                        blocks.push(serde_json::json!({
                            "type": "tool_use",
                            "id": call.get("id").and_then(|v| v.as_str()).unwrap_or_default(),
                            "name": tool_name(function),
                            "input": parse_arguments(function.get("arguments").unwrap_or(&serde_json::json!({}))),
                        }));
                    }
                }
                if !blocks.is_empty() {
                    turns.push(serde_json::json!({ "role": "assistant", "content": blocks }));
                }
            }
            _ => {
                let content = match item.get("content") {
                    Some(serde_json::Value::Array(parts)) => {
                        serde_json::Value::Array(parts.iter().map(messages_part).collect())
                    }
                    Some(other) => other.clone(),
                    None => serde_json::Value::Null,
                };
                turns.push(serde_json::json!({ "role": "user", "content": content }));
            }
        }
    }
    (turns, system)
}

/// OpenAI-style turns translated to Responses input items.
fn responses_items(items: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let mut translated = Vec::new();
    for item in items {
        if item.get("type").is_some() {
            translated.push(item.clone());
            continue;
        }
        let role = item.get("role").and_then(|v| v.as_str()).unwrap_or("user");
        match role {
            "tool" => translated.push(serde_json::json!({
                "type": "function_call_output",
                "call_id": item.get("tool_call_id").and_then(|v| v.as_str()).unwrap_or_default(),
                "output": content_text(item.get("content").unwrap_or(&serde_json::Value::Null)),
            })),
            "assistant" => {
                if let Some(serde_json::Value::String(text)) = item.get("content")
                    && !text.is_empty()
                {
                    translated.push(serde_json::json!({
                        "type": "message",
                        "role": "assistant",
                        "content": [{ "type": "output_text", "text": text }],
                    }));
                }
                if let Some(calls) = item.get("tool_calls").and_then(|v| v.as_array()) {
                    for call in calls {
                        let function = call.get("function").unwrap_or(call);
                        translated.push(serde_json::json!({
                            "type": "function_call",
                            "call_id": call.get("id").and_then(|v| v.as_str()).unwrap_or_default(),
                            "name": tool_name(function),
                            "arguments": match function.get("arguments") {
                                Some(serde_json::Value::String(raw)) => raw.clone(),
                                Some(other) => other.to_string(),
                                None => "{}".to_string(),
                            },
                        }));
                    }
                }
            }
            _ => translated.push(item.clone()),
        }
    }
    translated
}

/// Build the protocol-specific request body.
pub fn build_body(profile: &ProviderProfile, request: &ModelRequest) -> serde_json::Value {
    use nirman_domain::provider::Protocol;
    let model = if request.model_id.is_empty() {
        profile.model_id.clone()
    } else {
        request.model_id.clone()
    };
    let temperature = request
        .temperature_optional
        .unwrap_or(profile.request_settings.temperature);
    let mut body = match profile.protocol {
        Protocol::ChatCompletions => {
            let mut body = serde_json::json!({
                "model": model,
                "messages": request.messages_or_input_items,
            });
            if let Some(system) = &request.system_instructions {
                body["messages"]
                    .as_array_mut()
                    .expect("messages array")
                    .insert(
                        0,
                        serde_json::json!({ "role": "system", "content": system }),
                    );
            }
            if !request.tools.is_empty() {
                body["tools"] = serde_json::Value::Array(chat_tools(&request.tools));
            }
            if let Some(limit) = profile.request_settings.max_tokens {
                body["max_tokens"] = serde_json::json!(limit);
            }
            if request.stream {
                body["stream"] = serde_json::json!(true);
                // Ask for the terminal usage chunk even on a stream, so usage
                // is reported rather than estimated (TA §24.4).
                body["stream_options"] = serde_json::json!({ "include_usage": true });
            }
            if let Some(tier) = &request.service_tier_optional {
                body["service_tier"] = serde_json::json!(tier);
            }
            body["temperature"] = serde_json::json!(temperature);
            body
        }
        Protocol::Responses => {
            let mut body = serde_json::json!({
                "model": model,
                "input": responses_items(&request.messages_or_input_items),
            });
            if let Some(system) = &request.system_instructions {
                body["instructions"] = serde_json::json!(system);
            }
            if !request.tools.is_empty() {
                body["tools"] = serde_json::Value::Array(responses_tools(&request.tools));
            }
            if let Some(limit) = profile.request_settings.max_tokens {
                body["max_output_tokens"] = serde_json::json!(limit);
            }
            if request.stream {
                body["stream"] = serde_json::json!(true);
            }
            if let Some(tier) = &request.service_tier_optional {
                body["service_tier"] = serde_json::json!(tier);
            }
            if request
                .provider_background_optional
                .as_deref()
                .is_some_and(|mode| !mode.is_empty() && mode != "none")
            {
                // The provider's own background mode is an optimization; the
                // local control plane stays the persistence authority (TA §24.6).
                body["background"] = serde_json::json!(true);
            }
            body["temperature"] = serde_json::json!(temperature);
            body
        }
        Protocol::Messages => {
            let (turns, system_turns) = messages_turns(&request.messages_or_input_items);
            let mut body = serde_json::json!({
                "model": model,
                "messages": turns,
                "max_tokens": profile.request_settings.max_tokens.unwrap_or(4096),
            });
            let system = match (&request.system_instructions, system_turns.is_empty()) {
                (Some(instructions), false) => {
                    Some(format!("{instructions}\n\n{}", system_turns.join("\n\n")))
                }
                (Some(instructions), true) => Some(instructions.clone()),
                (None, false) => Some(system_turns.join("\n\n")),
                (None, true) => None,
            };
            if let Some(system) = system {
                body["system"] = serde_json::json!(system);
            }
            if !request.tools.is_empty() {
                body["tools"] = serde_json::Value::Array(messages_tools(&request.tools));
            }
            if request.stream {
                body["stream"] = serde_json::json!(true);
            }
            if let Some(tier) = &request.service_tier_optional {
                body["service_tier"] = serde_json::json!(tier);
            }
            body["temperature"] = serde_json::json!(temperature);
            body
        }
        Protocol::Custom => serde_json::json!({
            "model": model,
            "messages": request.messages_or_input_items,
        }),
    };
    apply_reasoning_effort(profile, request, &mut body);
    body
}

fn usage_number(object: &serde_json::Value, keys: &[&'static str]) -> Option<u64> {
    for key in keys {
        if let Some(value) = object.get(*key).and_then(|v| v.as_u64()) {
            return Some(value);
        }
    }
    None
}

pub(crate) fn parse_usage(body: &serde_json::Value) -> Option<TokenUsage> {
    let usage = body.get("usage")?.as_object()?;
    let input = usage_number(
        &serde_json::Value::Object(usage.clone()),
        &["input_tokens", "prompt_tokens"],
    );
    let output = usage_number(
        &serde_json::Value::Object(usage.clone()),
        &["output_tokens", "completion_tokens"],
    );
    let total = usage_number(&serde_json::Value::Object(usage.clone()), &["total_tokens"]);
    if input.is_none() && output.is_none() && total.is_none() {
        return None;
    }
    Some(TokenUsage {
        input_tokens: input,
        output_tokens: output,
        total_tokens: total.or(match (input, output) {
            (Some(a), Some(b)) => Some(a + b),
            _ => None,
        }),
        source: UsageSource::Reported,
    })
}

pub(crate) fn finish_reason_for(protocol: &str, raw: Option<&str>) -> FinishReason {
    let Some(raw) = raw else {
        return FinishReason::Stop;
    };
    match (protocol, raw) {
        (_, "stop") | (_, "end_turn") | (_, "stop_sequence") | (_, "completed") => {
            FinishReason::Stop
        }
        (_, "length") | (_, "max_tokens") | (_, "incomplete") | (_, "max_output_tokens") => {
            FinishReason::Length
        }
        (_, "tool_calls") | (_, "tool_use") | (_, "function_call") => FinishReason::ToolCalls,
        (_, "content_filter") => FinishReason::ContentFilter,
        _ => FinishReason::Other(raw.to_string()),
    }
}

/// One image-bearing content part as a normalized image block, when it carries
/// either inline bytes or a URL.
fn image_block(part: &serde_json::Value) -> Option<ResponseBlock> {
    let media_type = part
        .get(ImageBlockField::MediaType.as_str())
        .or_else(|| part.get(ImageBlockField::MimeType.as_str()))
        .and_then(|value| value.as_str())
        .unwrap_or(DEFAULT_IMAGE_MEDIA_TYPE)
        .to_string();
    let data_base64 = part
        .get(ImageBlockField::Data.as_str())
        .or_else(|| part.get(ImageBlockField::DataBase64.as_str()))
        .or_else(|| part.get(ImageBlockField::Result.as_str()))
        .and_then(|value| value.as_str())
        .map(str::to_string);
    let url = part
        .get(ImageBlockField::Url.as_str())
        .or_else(|| {
            part.get(ImageBlockField::ImageUrl.as_str())
                .and_then(|value| value.get(ImageBlockField::Url.as_str()).or(Some(value)))
        })
        .and_then(|value| value.as_str())
        .map(str::to_string);
    if data_base64.is_none() && url.is_none() {
        return None;
    }
    Some(ResponseBlock::Image {
        media_type,
        data_base64,
        url,
    })
}

fn invalid(detail: impl Into<String>) -> ProviderFailure {
    ProviderFailure::InvalidResponse {
        detail: detail.into(),
    }
}

fn type_matches(value: &serde_json::Value, expected: &str) -> bool {
    match expected {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => {
            value.as_i64().is_some()
                || value.as_u64().is_some()
                || value.as_f64().is_some_and(|number| number.fract() == 0.0)
        }
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => true,
    }
}

/// Validates `value` against the JSON Schema keywords the provider contract
/// relies on. Unknown keywords are ignored, so a richer schema is never
/// rejected merely because a keyword is not modelled here.
fn validate_against_schema(
    value: &serde_json::Value,
    schema: &serde_json::Value,
) -> Result<(), String> {
    let schema = match schema {
        serde_json::Value::Bool(true) => return Ok(()),
        serde_json::Value::Bool(false) => return Err("schema is false".to_string()),
        serde_json::Value::Object(object) => object,
        // A malformed schema cannot reject a well-formed value.
        _ => return Ok(()),
    };

    if let Some(expected) = schema.get("type") {
        let matches = match expected {
            serde_json::Value::String(name) => type_matches(value, name),
            serde_json::Value::Array(names) => names
                .iter()
                .filter_map(|name| name.as_str())
                .any(|name| type_matches(value, name)),
            _ => true,
        };
        if !matches {
            return Err(format!(
                "expected type {expected}, found {}",
                if value.is_object() {
                    "object"
                } else if value.is_array() {
                    "array"
                } else if value.is_string() {
                    "string"
                } else if value.is_boolean() {
                    "boolean"
                } else if value.is_null() {
                    "null"
                } else {
                    "number"
                }
            ));
        }
    }

    if let Some(options) = schema.get("enum").and_then(|v| v.as_array())
        && !options.contains(value)
    {
        return Err(format!(
            "value {value} is not one of the declared enum values"
        ));
    }
    if let Some(constant) = schema.get("const")
        && constant != value
    {
        return Err(format!("value {value} does not equal the declared const"));
    }

    if let Some(any_of) = schema.get("anyOf").and_then(|v| v.as_array())
        && !any_of
            .iter()
            .any(|candidate| validate_against_schema(value, candidate).is_ok())
    {
        return Err("value matches no anyOf branch".to_string());
    }
    if let Some(one_of) = schema.get("oneOf").and_then(|v| v.as_array()) {
        let matches = one_of
            .iter()
            .filter(|candidate| validate_against_schema(value, candidate).is_ok())
            .count();
        if matches != 1 {
            return Err(format!(
                "value matches {matches} oneOf branches, expected 1"
            ));
        }
    }
    if let Some(all_of) = schema.get("allOf").and_then(|v| v.as_array()) {
        for candidate in all_of {
            validate_against_schema(value, candidate)?;
        }
    }

    match value {
        serde_json::Value::Object(object) => {
            if let Some(required) = schema.get("required").and_then(|v| v.as_array()) {
                for name in required.iter().filter_map(|name| name.as_str()) {
                    if !object.contains_key(name) {
                        return Err(format!("required property \"{name}\" is missing"));
                    }
                }
            }
            if let Some(properties) = schema.get("properties").and_then(|v| v.as_object()) {
                for (name, property_schema) in properties {
                    if let Some(property) = object.get(name) {
                        validate_against_schema(property, property_schema)
                            .map_err(|detail| format!("property \"{name}\": {detail}"))?;
                    }
                }
                if schema.get("additionalProperties") == Some(&serde_json::Value::Bool(false)) {
                    for name in object.keys() {
                        if !properties.contains_key(name) {
                            return Err(format!("unexpected property \"{name}\""));
                        }
                    }
                }
            }
        }
        serde_json::Value::Array(items) => {
            if let Some(min) = schema.get("minItems").and_then(|v| v.as_u64())
                && (items.len() as u64) < min
            {
                return Err(format!("array has {} items, minimum is {min}", items.len()));
            }
            if let Some(max) = schema.get("maxItems").and_then(|v| v.as_u64())
                && (items.len() as u64) > max
            {
                return Err(format!("array has {} items, maximum is {max}", items.len()));
            }
            if let Some(item_schema) = schema.get("items") {
                for (index, item) in items.iter().enumerate() {
                    validate_against_schema(item, item_schema)
                        .map_err(|detail| format!("item {index}: {detail}"))?;
                }
            }
        }
        serde_json::Value::String(text) => {
            if let Some(min) = schema.get("minLength").and_then(|v| v.as_u64())
                && (text.chars().count() as u64) < min
            {
                return Err(format!("string is shorter than {min} characters"));
            }
            if let Some(max) = schema.get("maxLength").and_then(|v| v.as_u64())
                && (text.chars().count() as u64) > max
            {
                return Err(format!("string is longer than {max} characters"));
            }
        }
        serde_json::Value::Number(number) => {
            if let Some(minimum) = schema.get("minimum").and_then(|v| v.as_f64())
                && number.as_f64().is_some_and(|n| n < minimum)
            {
                return Err(format!("number is below the minimum {minimum}"));
            }
            if let Some(maximum) = schema.get("maximum").and_then(|v| v.as_f64())
                && number.as_f64().is_some_and(|n| n > maximum)
            {
                return Err(format!("number is above the maximum {maximum}"));
            }
        }
        _ => {}
    }
    Ok(())
}

/// Parse one successful provider response into the normalized shape.
pub fn parse_success(
    profile: &ProviderProfile,
    request: &ModelRequest,
    body: &serde_json::Value,
    latency_ms: u64,
) -> Result<NormalizedResponse, ProviderFailure> {
    let object = body
        .as_object()
        .ok_or_else(|| invalid("response is not a JSON object"))?;
    let provider_request_id = body.get("id").and_then(|v| v.as_str()).map(str::to_string);
    let mut blocks = Vec::new();
    let mut output_text_for_estimate = String::new();

    let finish_reason = match profile.protocol {
        nirman_domain::provider::Protocol::ChatCompletions => {
            let choices = body
                .get("choices")
                .and_then(|v| v.as_array())
                .ok_or_else(|| invalid("chat completions response has no choices array"))?;
            let choice = choices
                .first()
                .ok_or_else(|| invalid("chat completions response has an empty choices array"))?;
            let message = choice
                .get("message")
                .ok_or_else(|| invalid("chat completion choice has no message"))?;
            match message.get("content") {
                Some(serde_json::Value::String(text)) => {
                    output_text_for_estimate.push_str(text);
                    blocks.push(ResponseBlock::Text { text: text.clone() });
                }
                Some(serde_json::Value::Array(parts)) => {
                    for part in parts {
                        if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                            output_text_for_estimate.push_str(text);
                            blocks.push(ResponseBlock::Text {
                                text: text.to_string(),
                            });
                        } else if let Some(image) = image_block(part) {
                            blocks.push(image);
                        }
                    }
                }
                Some(serde_json::Value::Null) | None => {}
                Some(_) => {
                    return Err(invalid("chat completion content is neither text nor parts"));
                }
            }
            // A refusal is provider output, not an error to discard: it is
            // preserved as text so the caller sees what the model said
            // (TA §24.1).
            if let Some(refusal) = message.get("refusal").and_then(|v| v.as_str()) {
                output_text_for_estimate.push_str(refusal);
                blocks.push(ResponseBlock::Text {
                    text: refusal.to_string(),
                });
            }
            if let Some(calls) = message.get("tool_calls").and_then(|v| v.as_array()) {
                for call in calls {
                    let call_id = call
                        .get("id")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| invalid("tool call has no id"))?;
                    let function = call
                        .get("function")
                        .ok_or_else(|| invalid("tool call has no function"))?;
                    let name = function
                        .get("name")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| invalid("tool call function has no name"))?;
                    let arguments = tool_call_arguments(function.get("arguments"))?;
                    blocks.push(ResponseBlock::ToolCall {
                        call_id: call_id.to_string(),
                        name: name.to_string(),
                        arguments,
                    });
                }
            }
            finish_reason_for("chat", choice.get("finish_reason").and_then(|v| v.as_str()))
        }
        nirman_domain::provider::Protocol::Messages => {
            let content = body
                .get("content")
                .and_then(|v| v.as_array())
                .ok_or_else(|| invalid("messages response has no content array"))?;
            for part in content {
                match part.get("type").and_then(|v| v.as_str()) {
                    Some("text") => {
                        let text = part
                            .get("text")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| invalid("text block has no text"))?;
                        output_text_for_estimate.push_str(text);
                        blocks.push(ResponseBlock::Text {
                            text: text.to_string(),
                        });
                    }
                    Some("tool_use") => {
                        let call_id = part
                            .get("id")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| invalid("tool_use block has no id"))?;
                        let name = part
                            .get("name")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| invalid("tool_use block has no name"))?;
                        blocks.push(ResponseBlock::ToolCall {
                            call_id: call_id.to_string(),
                            name: name.to_string(),
                            arguments: part.get("input").cloned().unwrap_or(serde_json::json!({})),
                        });
                    }
                    Some(kind) if kind == IMAGE_BLOCK_KIND => {
                        if let Some(image) =
                            image_block(part.get(ImageBlockField::Source.as_str()).unwrap_or(part))
                        {
                            blocks.push(image);
                        }
                    }
                    _ => {}
                }
            }
            finish_reason_for("messages", body.get("stop_reason").and_then(|v| v.as_str()))
        }
        nirman_domain::provider::Protocol::Responses => {
            let output = body
                .get("output")
                .and_then(|v| v.as_array())
                .ok_or_else(|| invalid("responses payload has no output array"))?;
            for item in output {
                match item.get("type").and_then(|v| v.as_str()) {
                    Some("message") => {
                        if let Some(content) = item.get("content").and_then(|v| v.as_array()) {
                            for part in content {
                                if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                                    output_text_for_estimate.push_str(text);
                                    blocks.push(ResponseBlock::Text {
                                        text: text.to_string(),
                                    });
                                } else if let Some(refusal) =
                                    part.get("refusal").and_then(|v| v.as_str())
                                {
                                    // Refusal information is never discarded
                                    // (TA §24.1).
                                    output_text_for_estimate.push_str(refusal);
                                    blocks.push(ResponseBlock::Text {
                                        text: refusal.to_string(),
                                    });
                                }
                            }
                        }
                    }
                    Some("function_call") => {
                        let call_id = item
                            .get("call_id")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| invalid("function_call has no call_id"))?;
                        let name = item
                            .get("name")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| invalid("function_call has no name"))?;
                        let arguments = tool_call_arguments(item.get("arguments"))?;
                        blocks.push(ResponseBlock::ToolCall {
                            call_id: call_id.to_string(),
                            name: name.to_string(),
                            arguments,
                        });
                    }
                    _ => {}
                }
            }
            finish_reason_for("responses", body.get("status").and_then(|v| v.as_str()))
        }
        nirman_domain::provider::Protocol::Custom => {
            let text = body
                .get("text")
                .and_then(|v| v.as_str())
                .ok_or_else(|| invalid("custom protocol response has no text field"))?;
            output_text_for_estimate.push_str(text);
            blocks.push(ResponseBlock::Text {
                text: text.to_string(),
            });
            FinishReason::Stop
        }
    };

    if blocks.is_empty() {
        return Err(invalid("response contained no content blocks"));
    }

    if let Some(schema) = &request.response_schema_optional {
        let text = blocks
            .iter()
            .filter_map(|block| match block {
                ResponseBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>();
        let value: serde_json::Value = serde_json::from_str(&text).map_err(|error| {
            invalid(format!(
                "structured output was required but the response is not valid JSON: {error}"
            ))
        })?;
        validate_against_schema(&value, schema).map_err(|detail| {
            invalid(format!(
                "structured output does not match the response schema: {detail}"
            ))
        })?;
        blocks.push(ResponseBlock::StructuredOutput { value });
    }

    let _ = object;
    let usage = match parse_usage(body) {
        Some(usage) => usage,
        None => {
            let prompt_text = request
                .messages_or_input_items
                .iter()
                .filter_map(|item| item.get("content").and_then(|v| v.as_str()))
                .collect::<String>();
            let input = estimate_tokens(&prompt_text);
            let output = estimate_tokens(&output_text_for_estimate);
            TokenUsage {
                input_tokens: Some(input),
                output_tokens: Some(output),
                total_tokens: Some(input + output),
                source: UsageSource::Estimated,
            }
        }
    };

    Ok(NormalizedResponse {
        request_id: request.request_id.clone(),
        provider_request_id,
        provider_profile_id: profile.provider_profile_id.clone(),
        model_id: if request.model_id.is_empty() {
            profile.model_id.clone()
        } else {
            request.model_id.clone()
        },
        blocks,
        usage,
        finish_reason,
        retryable: false,
        latency_ms,
        reasoning_effort: resolve_reasoning_effort(profile, request),
    })
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_IMAGE_MEDIA_TYPE, IMAGE_BLOCK_KIND, IMAGE_URL_PART_KIND, ImageBlockField,
        image_block, messages_part,
    };
    use nirman_domain::provider::ResponseBlock;

    #[test]
    fn an_inline_image_block_round_trips_through_its_named_fields() {
        let part = serde_json::json!({
            (ImageBlockField::Type.as_str()): IMAGE_BLOCK_KIND,
            (ImageBlockField::MediaType.as_str()): "image/png",
            (ImageBlockField::Data.as_str()): "iVBORw0KGgo=",
        });
        let block = image_block(&part).expect("an inline image part is a block");
        assert_eq!(
            block,
            ResponseBlock::Image {
                media_type: "image/png".into(),
                data_base64: Some("iVBORw0KGgo=".into()),
                url: None,
            }
        );
        let value = serde_json::to_value(&block).expect("serialize");
        let restored: ResponseBlock = serde_json::from_value(value).expect("deserialize");
        assert_eq!(restored, block);
    }

    #[test]
    fn a_url_image_block_round_trips_without_an_invented_media_type() {
        let url = "https://example.test/image.png";
        let part = serde_json::json!({
            (ImageBlockField::ImageUrl.as_str()): {
                (ImageBlockField::Url.as_str()): url,
            },
        });
        let block = image_block(&part).expect("a url image part is a block");
        assert_eq!(
            block,
            ResponseBlock::Image {
                media_type: DEFAULT_IMAGE_MEDIA_TYPE.into(),
                data_base64: None,
                url: Some(url.into()),
            }
        );
        let value = serde_json::to_value(&block).expect("serialize");
        let restored: ResponseBlock = serde_json::from_value(value).expect("deserialize");
        assert_eq!(restored, block);
    }

    #[test]
    fn an_image_part_without_a_payload_is_not_a_block() {
        let part = serde_json::json!({
            (ImageBlockField::Type.as_str()): IMAGE_BLOCK_KIND,
            (ImageBlockField::MediaType.as_str()): "image/png",
        });
        assert!(image_block(&part).is_none());
    }

    #[test]
    fn an_openai_image_part_translates_to_an_anthropic_image_block() {
        let url = "https://example.test/image.png";
        let part = serde_json::json!({
            (ImageBlockField::Type.as_str()): IMAGE_URL_PART_KIND,
            (ImageBlockField::ImageUrl.as_str()): {
                (ImageBlockField::Url.as_str()): url,
            },
        });
        let translated = messages_part(&part);
        assert_eq!(translated[ImageBlockField::Type.as_str()], IMAGE_BLOCK_KIND);
        assert_eq!(
            translated[ImageBlockField::Source.as_str()][ImageBlockField::Url.as_str()],
            url
        );
    }
}
