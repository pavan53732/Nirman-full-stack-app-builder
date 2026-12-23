//! M3 provider-runtime tests: one authenticated request, normalization, timeout,
//! cancellation, typed failures, and durable usage, against a local stub server.

mod support;

use nirman_domain::attempt::AttemptState;
use nirman_domain::provider::{
    AttentionReliabilityProfile, Capability, CircuitState, CompatibilityMode,
    EffortParameterMapping, FinishReason, ProfileDefect, Protocol, ProviderFailure,
    ProviderProfile, ProviderStatus, ReasoningCapabilityProfile, ReasoningEffort,
    ReasoningSettings, RequestSettings, ResponseBlock, TriState, UsageSource,
};
use nirman_provider::credential::{MemoryCredentialStore, Secret};
use nirman_provider::{CredentialStore, ModelRequest, ProviderRuntime};
use support::{Reply, start};
use tokio_util::sync::CancellationToken;

const SECRET: &str = "sk-test-0123456789abcdef";

fn profile(
    base_url: &str,
    compatibility_mode: CompatibilityMode,
    protocol: Protocol,
) -> ProviderProfile {
    ProviderProfile {
        provider_profile_id: "profile-1".into(),
        display_name: "Stub".into(),
        compatibility_mode,
        protocol,
        base_url: base_url.to_string(),
        api_key_secret_ref: "keyring:provider/profile-1".into(),
        custom_headers_secret_refs: Vec::new(),
        model_id: "test-model".into(),
        vision_model_id: None,
        reasoning_model_id: None,
        organization_id: None,
        project_id: None,
        capabilities: vec![Capability::Text],
        capability_overrides: Vec::new(),
        attention_capabilities: AttentionReliabilityProfile::default(),
        reasoning_capability_profile: ReasoningCapabilityProfile::default(),
        default_reasoning_effort: ReasoningEffort::Normal,
        request_settings: RequestSettings {
            temperature: 0.0,
            max_tokens: Some(64),
            timeout_seconds: 5,
            retry_policy: None,
        },
        privacy_policy: None,
        network_policy: None,
        enabled: true,
        status: ProviderStatus::Configured,
        last_connection_test: None,
        created_at: "2026-01-01T00:00:00Z".into(),
        updated_at: "2026-01-01T00:00:00Z".into(),
        provider_circuit_state: CircuitState::Closed,
    }
}

fn store() -> MemoryCredentialStore {
    let store = MemoryCredentialStore::new();
    store
        .put("keyring:provider/profile-1", &Secret::new(SECRET))
        .expect("seed credential");
    store
}

fn chat_reply() -> serde_json::Value {
    serde_json::json!({
        "id": "chatcmpl-1",
        "object": "chat.completion",
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": "Hello from the stub." },
            "finish_reason": "stop"
        }],
        "usage": { "prompt_tokens": 11, "completion_tokens": 7, "total_tokens": 18 }
    })
}

#[tokio::test]
async fn one_authenticated_request_is_normalized_and_persisted() {
    let server = start(Reply::json(200, chat_reply())).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let request = ModelRequest::text("req-1", "task-1", "worker-1", "Say hello");
    let outcome = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &request,
            CancellationToken::new(),
        )
        .await
        .expect("request succeeds");

    assert_eq!(outcome.response.request_id, "req-1");
    assert_eq!(outcome.response.text(), "Hello from the stub.");
    assert_eq!(outcome.response.finish_reason, FinishReason::Stop);
    assert_eq!(outcome.response.usage.source, UsageSource::Reported);
    assert_eq!(outcome.response.usage.input_tokens, Some(11));
    assert_eq!(outcome.response.usage.output_tokens, Some(7));
    assert_eq!(
        outcome.response.provider_request_id.as_deref(),
        Some("chatcmpl-1")
    );

    // Durable usage carries the request identity and the provider/model identity.
    assert_eq!(outcome.usage.len(), 2);
    assert!(
        outcome
            .usage
            .iter()
            .all(|record| record.task_id == "task-1")
    );
    assert!(
        outcome
            .usage
            .iter()
            .all(|record| record.worker_id == "worker-1")
    );
    // UsageRecord.providerRequestId is a required string (SCHEMAS §2.33).
    assert!(
        outcome
            .usage
            .iter()
            .all(|record| record.provider_request_id == "chatcmpl-1")
    );
    assert_eq!(outcome.attempt.provider_profile_id, "profile-1");
    assert_eq!(outcome.attempt.model_id, "test-model");
    assert_eq!(outcome.attempt.attempt_state.as_str(), "COMPLETED");
    assert_eq!(outcome.attempt.usage_record_ids.len(), 2);
    // SCHEMAS §2.131 declares provenanceId: string, never null.
    assert!(
        !outcome.attempt.provenance_id.is_empty(),
        "the attempt links to its provenance record"
    );
    let attempt_json = serde_json::to_value(&outcome.attempt).expect("attempt json");
    assert!(attempt_json["provenanceId"].is_string());
    assert_eq!(attempt_json["provenanceId"], outcome.attempt.provenance_id);
    assert_eq!(
        outcome.effect.reconciliation_state.as_str(),
        "KNOWN_SUCCESS"
    );

    // The request went where the profile said, with the keychain secret and no
    // secret anywhere in the durable records.
    let recorded = server.recorded();
    assert_eq!(recorded.len(), 1);
    assert!(
        recorded[0]
            .request_line
            .starts_with("POST /v1/chat/completions")
    );
    assert_eq!(
        recorded[0].header("authorization"),
        Some(format!("Bearer {SECRET}"))
    );
    let body: serde_json::Value =
        serde_json::from_str(&recorded[0].body).expect("request body json");
    assert_eq!(body["model"], "test-model");
    assert_eq!(body["messages"][0]["content"], "Say hello");
    let durable = serde_json::to_string(&(
        outcome.response,
        outcome.attempt,
        outcome.effect,
        outcome.usage,
    ))
    .expect("serialize");
    assert!(
        !durable.contains(SECRET),
        "the key must never reach a durable record"
    );
}

#[tokio::test]
async fn an_authentication_failure_is_typed_and_redacted() {
    let server = start(Reply::raw(
        401,
        &format!("{{\"error\":\"bad key {SECRET}\"}}"),
    ))
    .await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let request = ModelRequest::text("req-2", "task-1", "worker-1", "hello");
    let error = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &request,
            CancellationToken::new(),
        )
        .await
        .expect_err("401 fails");

    match &error.failure {
        ProviderFailure::Authentication { status, detail } => {
            assert_eq!(*status, Some(401));
            assert!(!detail.contains(SECRET), "failure detail must be redacted");
            assert!(detail.contains("[REDACTED]"));
        }
        other => panic!("expected authentication failure, got {other:?}"),
    }
    assert!(
        !error.failure.is_retryable(),
        "an auth failure is never retried blindly"
    );
    let attempt = error.attempt.expect("attempt recorded");
    assert_eq!(attempt.attempt_state.as_str(), "FAILED");
    assert!(
        !attempt.provenance_id.is_empty(),
        "a failed attempt still links to its provenance record"
    );
    assert_eq!(
        error
            .effect
            .expect("effect recorded")
            .reconciliation_state
            .as_str(),
        "KNOWN_FAILURE"
    );
}

#[tokio::test]
async fn a_rate_limit_preserves_the_provider_wait() {
    let server =
        start(Reply::raw(429, "{\"error\":\"slow down\"}").header("retry-after", "7")).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let error = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &ModelRequest::text("req-3", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect_err("429 fails");
    match error.failure {
        ProviderFailure::RateLimited { retry_after_ms, .. } => {
            assert_eq!(retry_after_ms, Some(7_000));
        }
        other => panic!("expected rate limit, got {other:?}"),
    }
}

#[tokio::test]
async fn a_malformed_response_is_rejected_as_untrusted() {
    let server = start(Reply::raw(200, "this is not json")).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let error = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &ModelRequest::text("req-4", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect_err("malformed response fails");
    assert!(matches!(
        error.failure,
        ProviderFailure::InvalidResponse { .. }
    ));
    assert_eq!(
        error.attempt.expect("attempt").attempt_state.as_str(),
        "FAILED"
    );
}

#[tokio::test]
async fn a_structured_payload_without_content_is_rejected() {
    let server = start(Reply::json(
        200,
        serde_json::json!({ "id": "x", "choices": [] }),
    ))
    .await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let error = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &ModelRequest::text("req-5", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect_err("empty choices fails");
    assert!(matches!(
        error.failure,
        ProviderFailure::InvalidResponse { .. }
    ));
}

#[tokio::test]
async fn a_timeout_is_an_unknown_effect_that_must_be_reconciled() {
    let server = start(Reply::json(200, chat_reply()).hang()).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let mut profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    profile.request_settings.timeout_seconds = 1;
    let started = std::time::Instant::now();
    let error = runtime
        .execute(
            &profile,
            &ModelRequest::text("req-6", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect_err("timeout fails");
    assert!(started.elapsed() < std::time::Duration::from_secs(4));
    assert!(matches!(error.failure, ProviderFailure::Timeout { .. }));
    let attempt = error.attempt.expect("attempt recorded");
    assert_eq!(attempt.attempt_state.as_str(), "UNKNOWN");
    let effect = error.effect.expect("effect recorded");
    assert_eq!(effect.reconciliation_state.as_str(), "UNKNOWN");
    assert!(
        !effect.retry_permitted(),
        "an unknown outcome is never retried blindly"
    );
}

#[tokio::test]
async fn a_cancelled_request_never_reports_success() {
    let server = start(Reply::json(200, chat_reply()).hang()).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let cancel = CancellationToken::new();
    let token = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        token.cancel();
    });
    let error = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &ModelRequest::text("req-7", "task-1", "worker-1", "hello"),
            cancel,
        )
        .await
        .expect_err("cancelled request fails");
    assert!(matches!(error.failure, ProviderFailure::Cancelled));
    assert_eq!(
        error.attempt.expect("attempt").attempt_state.as_str(),
        "CANCELLED"
    );
}

#[tokio::test]
async fn usage_is_estimated_when_the_provider_reports_none() {
    let body = serde_json::json!({
        "id": "chatcmpl-2",
        "choices": [{ "message": { "role": "assistant", "content": "abcdefghijkl" }, "finish_reason": "stop" }]
    });
    let server = start(Reply::json(200, body)).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let outcome = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &ModelRequest::text("req-8", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect("request succeeds");
    assert_eq!(outcome.response.usage.source, UsageSource::Estimated);
    assert!(outcome.response.usage.input_tokens.unwrap_or(0) > 0);
    assert!(
        outcome
            .usage
            .iter()
            .all(|record| record.attribution_status.as_str() == "ESTIMATED")
    );
}

#[tokio::test]
async fn an_anthropic_profile_normalizes_tool_use_blocks() {
    let body = serde_json::json!({
        "id": "msg_1",
        "type": "message",
        "role": "assistant",
        "content": [
            { "type": "text", "text": "Running the tool." },
            { "type": "tool_use", "id": "call_1", "name": "read_file", "input": { "path": "a.txt" } }
        ],
        "stop_reason": "tool_use",
        "usage": { "input_tokens": 20, "output_tokens": 5 }
    });
    let server = start(Reply::json(200, body)).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let outcome = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::AnthropicCompatible,
                Protocol::Messages,
            ),
            &ModelRequest::text("req-9", "task-1", "worker-1", "read a file"),
            CancellationToken::new(),
        )
        .await
        .expect("request succeeds");

    assert_eq!(outcome.response.blocks.len(), 2);
    assert!(matches!(
        &outcome.response.blocks[1],
        ResponseBlock::ToolCall { call_id, name, arguments }
        if call_id == "call_1" && name == "read_file" && arguments["path"] == "a.txt"
    ));
    assert_eq!(outcome.response.finish_reason, FinishReason::ToolCalls);
    let recorded = server.recorded();
    assert_eq!(recorded[0].header("x-api-key"), Some(SECRET.to_string()));
    assert!(recorded[0].header("anthropic-version").is_some());
    assert_eq!(recorded[0].request_line, "POST /v1/messages HTTP/1.1");
}

#[tokio::test]
async fn a_missing_credential_stops_before_the_network() {
    let server = start(Reply::json(200, chat_reply())).await;
    let runtime = ProviderRuntime::new(MemoryCredentialStore::new()).expect("runtime");
    let error = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &ModelRequest::text("req-10", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect_err("no credential");
    assert!(matches!(
        error.failure,
        ProviderFailure::Configuration { .. }
    ));
    assert!(error.attempt.is_none());
    assert!(server.recorded().is_empty(), "no request may be issued");
}

#[tokio::test]
async fn an_invalid_profile_never_reaches_the_network() {
    let server = start(Reply::json(200, chat_reply())).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let mut profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    profile.api_key_secret_ref = "sk-a-raw-key".into();
    let error = runtime
        .execute(
            &profile,
            &ModelRequest::text("req-11", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect_err("raw key in the reference is rejected");
    match error.failure {
        ProviderFailure::Configuration { detail } => {
            assert_eq!(
                detail,
                format!(
                    "provider profile rejected: {}",
                    ProfileDefect::RawCredentialInProfile.code()
                )
            );
        }
        other => panic!("expected configuration failure, got {other:?}"),
    }
    assert!(server.recorded().is_empty());
}

fn tool_definition() -> serde_json::Value {
    serde_json::json!({
        "name": "read_file",
        "description": "Read a file",
        "parameters": {
            "type": "object",
            "properties": { "path": { "type": "string" } },
            "required": ["path"]
        }
    })
}

#[test]
fn responses_requests_translate_tools_and_tool_turns() {
    let profile = profile(
        "https://api.example.test/v1",
        CompatibilityMode::OpenaiCompatible,
        Protocol::Responses,
    );
    let mut request = ModelRequest::text("req-tools-1", "task-1", "worker-1", "hi");
    request.tools = vec![tool_definition()];
    request.messages_or_input_items = vec![
        serde_json::json!({ "role": "user", "content": "read a.txt" }),
        serde_json::json!({
            "role": "assistant",
            "content": null,
            "tool_calls": [{
                "id": "call_1",
                "type": "function",
                "function": { "name": "read_file", "arguments": "{\"path\":\"a.txt\"}" }
            }]
        }),
        serde_json::json!({ "role": "tool", "tool_call_id": "call_1", "content": "hello" }),
    ];
    let body = nirman_provider::normalize::build_body(&profile, &request);
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["name"], "read_file");
    assert_eq!(body["tools"][0]["description"], "Read a file");
    assert_eq!(body["tools"][0]["parameters"]["required"][0], "path");
    assert_eq!(body["input"][1]["type"], "function_call");
    assert_eq!(body["input"][1]["call_id"], "call_1");
    assert_eq!(body["input"][2]["type"], "function_call_output");
    assert_eq!(body["input"][2]["output"], "hello");
}

#[test]
fn messages_requests_translate_tools_and_tool_turns() {
    let profile = profile(
        "https://api.example.test/v1",
        CompatibilityMode::AnthropicCompatible,
        Protocol::Messages,
    );
    let mut request = ModelRequest::text("req-tools-2", "task-1", "worker-1", "hi");
    request.tools = vec![tool_definition()];
    request.messages_or_input_items = vec![
        serde_json::json!({ "role": "user", "content": "read a.txt" }),
        serde_json::json!({
            "role": "assistant",
            "content": "reading",
            "tool_calls": [{
                "id": "call_1",
                "type": "function",
                "function": { "name": "read_file", "arguments": "{\"path\":\"a.txt\"}" }
            }]
        }),
        serde_json::json!({ "role": "tool", "tool_call_id": "call_1", "content": "hello" }),
    ];
    let body = nirman_provider::normalize::build_body(&profile, &request);
    assert_eq!(body["tools"][0]["name"], "read_file");
    assert_eq!(body["tools"][0]["input_schema"]["required"][0], "path");
    assert_eq!(body["messages"][0]["role"], "user");
    assert_eq!(body["messages"][1]["role"], "assistant");
    assert_eq!(body["messages"][1]["content"][0]["type"], "text");
    assert_eq!(body["messages"][1]["content"][1]["type"], "tool_use");
    assert_eq!(body["messages"][1]["content"][1]["id"], "call_1");
    assert_eq!(body["messages"][1]["content"][1]["input"]["path"], "a.txt");
    assert_eq!(body["messages"][2]["role"], "user");
    assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
    assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "call_1");
}

#[tokio::test]
async fn a_required_response_schema_is_enforced() {
    let schema = serde_json::json!({
        "type": "object",
        "required": ["answer"],
        "properties": { "answer": { "type": "integer" } },
        "additionalProperties": false
    });
    let matching = serde_json::json!({
        "id": "chatcmpl-schema",
        "choices": [{ "message": { "role": "assistant", "content": "{\"answer\": 42}" }, "finish_reason": "stop" }]
    });
    let server = start(Reply::json(200, matching)).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let mut structured_profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    structured_profile
        .capabilities
        .push(Capability::StructuredOutput);
    let mut request = ModelRequest::text("req-schema-1", "task-1", "worker-1", "answer");
    request.response_schema_optional = Some(schema.clone());
    let outcome = runtime
        .execute(&structured_profile, &request, CancellationToken::new())
        .await
        .expect("matching structured output succeeds");
    assert!(matches!(
        outcome.response.blocks.last(),
        Some(ResponseBlock::StructuredOutput { value }) if value["answer"] == 42
    ));

    let mismatched = serde_json::json!({
        "id": "chatcmpl-schema-2",
        "choices": [{ "message": { "role": "assistant", "content": "{\"answer\": \"forty-two\"}" }, "finish_reason": "stop" }]
    });
    let server = start(Reply::json(200, mismatched)).await;
    let mut profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    profile.capabilities.push(Capability::StructuredOutput);
    let error = runtime
        .execute(&profile, &request, CancellationToken::new())
        .await
        .expect_err("mismatched structured output fails");
    match error.failure {
        ProviderFailure::InvalidResponse { detail } => {
            assert!(
                detail.contains("does not match the response schema"),
                "{detail}"
            );
        }
        other => panic!("expected invalid response, got {other:?}"),
    }
}

#[tokio::test]
async fn a_post_send_transport_error_is_unknown_and_not_retryable() {
    let server = start(Reply::json(200, chat_reply()).close_without_response()).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let error = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &ModelRequest::text("req-transport-1", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect_err("a dropped connection fails");
    assert!(matches!(
        error.failure,
        ProviderFailure::TransportUnknown { .. }
    ));
    assert!(!error.failure.is_retryable());
    assert_eq!(
        error.attempt.expect("attempt").attempt_state.as_str(),
        "UNKNOWN"
    );
    let effect = error.effect.expect("effect");
    assert_eq!(
        effect.request_state,
        nirman_domain::effects::RequestState::Sent
    );
    assert_eq!(effect.reconciliation_state.as_str(), "UNKNOWN");
    assert!(!effect.retry_permitted());
}

#[tokio::test]
async fn an_authentication_failure_opens_the_circuit_and_blocks_the_next_request() {
    let server = start(Reply::raw(401, "{\"error\":\"bad key\"}")).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    runtime
        .execute(
            &profile,
            &ModelRequest::text("req-circuit-1", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect_err("401 fails");
    assert_eq!(
        runtime.provider_status("profile-1"),
        Some(ProviderStatus::Unavailable)
    );
    assert_eq!(runtime.circuit_state("profile-1"), CircuitState::Open);

    let error = runtime
        .execute(
            &profile,
            &ModelRequest::text("req-circuit-2", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect_err("the open circuit blocks the request");
    match error.failure {
        ProviderFailure::Configuration { detail } => {
            assert!(detail.contains("circuit is open"), "{detail}");
        }
        other => panic!("expected configuration failure, got {other:?}"),
    }
    assert_eq!(
        server.recorded().len(),
        1,
        "the second request is never sent"
    );
}

#[tokio::test]
async fn a_successful_request_marks_the_provider_authenticated() {
    let server = start(Reply::json(200, chat_reply())).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &ModelRequest::text("req-health-1", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect("request succeeds");
    assert_eq!(
        runtime.provider_status("profile-1"),
        Some(ProviderStatus::Authenticated)
    );
    assert_eq!(runtime.circuit_state("profile-1"), CircuitState::Closed);
}

#[tokio::test]
async fn a_200_with_a_provider_error_object_is_a_typed_failure() {
    let server = start(Reply::json(
        200,
        serde_json::json!({ "error": { "message": "bad request", "type": "invalid_request_error" } }),
    ))
    .await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let error = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &ModelRequest::text("req-error-1", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect_err("a declared error is not success");
    assert!(matches!(
        error.failure,
        ProviderFailure::Configuration { .. }
    ));
    assert_eq!(
        error.effect.expect("effect").reconciliation_state.as_str(),
        "KNOWN_FAILURE"
    );
}

#[tokio::test]
async fn undeclared_tool_and_vision_capabilities_are_refused_before_the_network() {
    let server = start(Reply::json(200, chat_reply())).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );

    let mut request = ModelRequest::text("req-cap-1", "task-1", "worker-1", "hello");
    request.tools = vec![tool_definition()];
    let error = runtime
        .execute(&profile, &request, CancellationToken::new())
        .await
        .expect_err("tool calling is not declared");
    assert!(matches!(
        error.failure,
        ProviderFailure::Configuration { .. }
    ));

    let mut request = ModelRequest::text("req-cap-2", "task-1", "worker-1", "hello");
    request.modalities = vec!["image".into()];
    let error = runtime
        .execute(&profile, &request, CancellationToken::new())
        .await
        .expect_err("vision is not declared");
    assert!(matches!(
        error.failure,
        ProviderFailure::Configuration { .. }
    ));
    assert!(server.recorded().is_empty());
}

fn reasoning_profile() -> ReasoningCapabilityProfile {
    ReasoningCapabilityProfile {
        supports_native_reasoning: TriState::True,
        supported_effort_levels: vec![ReasoningEffort::Normal, ReasoningEffort::Extended],
        max_reasoning_tokens: None,
        reasoning_usage: UsageSource::Reported,
        effort_parameter_mapping: vec![EffortParameterMapping {
            effort_level: ReasoningEffort::Extended,
            provider_parameters: serde_json::json!({ "reasoning": { "effort": "high" } }),
        }],
        supports_per_request_effort_change: true,
        supports_continuation: TriState::Unknown,
    }
}

fn reasoning_settings(effort: ReasoningEffort) -> ReasoningSettings {
    ReasoningSettings {
        effort_level: effort,
        max_reasoning_tokens_optional: None,
        max_reasoning_time_ms_optional: None,
        provider_native_parameters: None,
        deliberation_id: None,
        pass_number: None,
        effort_grant_id: None,
    }
}

#[tokio::test]
async fn reasoning_effort_is_mapped_to_provider_parameters_and_recorded() {
    let server = start(Reply::json(200, chat_reply())).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let mut profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    profile.reasoning_capability_profile = reasoning_profile();
    let mut request = ModelRequest::text("req-reason-1", "task-1", "worker-1", "think");
    request.reasoning_settings = Some(reasoning_settings(ReasoningEffort::Extended));

    let outcome = runtime
        .execute(&profile, &request, CancellationToken::new())
        .await
        .expect("request succeeds");

    let recorded = server.recorded();
    let body: serde_json::Value =
        serde_json::from_str(&recorded[0].body).expect("request body json");
    assert_eq!(
        body["reasoning"]["effort"], "high",
        "the effort mapping reaches the provider request"
    );

    let effort = outcome
        .response
        .reasoning_effort
        .expect("the mapping is recorded on the response");
    assert_eq!(effort.requested_effort, ReasoningEffort::Extended);
    assert_eq!(effort.granted_effort, ReasoningEffort::Extended);
    assert!(effort.constraint.is_none());
    assert_eq!(
        effort.provider_parameters["reasoning"]["effort"],
        serde_json::json!("high")
    );
}

#[test]
fn an_unsupported_reasoning_effort_is_downgraded_and_constrained() {
    let mut profile = profile(
        "https://api.example.test/v1",
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    profile.reasoning_capability_profile = reasoning_profile();
    let mut request = ModelRequest::text("req-reason-2", "task-1", "worker-1", "think");
    request.reasoning_settings = Some(reasoning_settings(ReasoningEffort::Exhaustive));

    let body = nirman_provider::normalize::build_body(&profile, &request);
    assert_eq!(
        body["reasoning"]["effort"], "high",
        "the request is downgraded to the highest supported level"
    );

    let outcome = nirman_provider::normalize::resolve_reasoning_effort(&profile, &request)
        .expect("reasoning settings produce an outcome");
    assert_eq!(outcome.requested_effort, ReasoningEffort::Exhaustive);
    assert_eq!(outcome.granted_effort, ReasoningEffort::Extended);
    let constraint = outcome.constraint.expect("the downgrade is recorded");
    assert!(constraint.contains("downgraded"), "{constraint}");
}

#[test]
fn a_reasoning_effort_without_a_parameter_mapping_is_constrained() {
    let mut profile = profile(
        "https://api.example.test/v1",
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    profile.reasoning_capability_profile = reasoning_profile();
    profile
        .reasoning_capability_profile
        .supported_effort_levels
        .push(ReasoningEffort::Deep);
    let mut request = ModelRequest::text("req-reason-3", "task-1", "worker-1", "think");
    request.reasoning_settings = Some(reasoning_settings(ReasoningEffort::Deep));

    let outcome = nirman_provider::normalize::resolve_reasoning_effort(&profile, &request)
        .expect("reasoning settings produce an outcome");
    assert_eq!(outcome.granted_effort, ReasoningEffort::Deep);
    assert!(outcome.provider_parameters.is_null());
    let constraint = outcome.constraint.expect("the missing mapping is recorded");
    assert!(constraint.contains("no parameter mapping"), "{constraint}");
}

#[tokio::test]
async fn the_external_effect_carries_its_grant_and_idempotency_identity() {
    let server = start(Reply::json(200, chat_reply())).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    let request = ModelRequest::text("req-effect-1", "task-1", "worker-1", "hello");
    let outcome = runtime
        .execute(&profile, &request, CancellationToken::new())
        .await
        .expect("request succeeds");

    assert_eq!(
        outcome.effect.authority_grant_id.as_deref(),
        Some("req-effect-1:provider-authority-grant")
    );
    let key = outcome
        .effect
        .idempotency_key
        .expect("the effect carries an idempotency key");
    assert!(key.starts_with("provider-request:req-effect-1:"), "{key}");
    let fingerprint = nirman_provider::client::request_fingerprint(&request);
    assert_eq!(key, format!("provider-request:req-effect-1:{fingerprint}"));
}

#[tokio::test]
async fn a_failed_request_effect_also_carries_its_grant_and_idempotency_identity() {
    let server = start(Reply::raw(401, "{\"error\":\"bad key\"}")).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let request = ModelRequest::text("req-effect-2", "task-1", "worker-1", "hello");
    let error = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &request,
            CancellationToken::new(),
        )
        .await
        .expect_err("401 fails");
    let effect = error.effect.expect("effect recorded");
    assert_eq!(
        effect.authority_grant_id.as_deref(),
        Some("req-effect-2:provider-authority-grant")
    );
    assert!(
        effect
            .idempotency_key
            .as_deref()
            .is_some_and(|key| key.starts_with("provider-request:req-effect-2:"))
    );
}

#[test]
fn model_request_carries_the_request_contract_fields_and_reads_legacy_payloads() {
    let mut request = ModelRequest::text("req-fields-1", "task-1", "worker-1", "hello");
    assert!(request.session_id.is_none());
    assert!(request.trace_id.is_none());
    assert!(request.context_classification.is_none());
    assert!(request.tool_policy.is_none());
    assert!(request.maximum_context_limit.is_none());

    request.session_id = Some("session-1".into());
    request.trace_id = Some("trace-1".into());
    request.context_classification = Some("dense".into());
    request.tool_policy = Some(serde_json::json!({ "allowed": ["read_file"] }));
    request.maximum_context_limit = Some(8192);
    let value = serde_json::to_value(&request).expect("serialize");
    assert_eq!(value["sessionId"], "session-1");
    assert_eq!(value["traceId"], "trace-1");
    assert_eq!(value["contextClassification"], "dense");
    assert_eq!(value["toolPolicy"]["allowed"][0], "read_file");
    assert_eq!(value["maximumContextLimit"], 8192);

    let mut legacy = value.clone();
    for key in [
        "sessionId",
        "traceId",
        "contextClassification",
        "toolPolicy",
        "maximumContextLimit",
    ] {
        legacy.as_object_mut().expect("object").remove(key);
    }
    let restored: ModelRequest = serde_json::from_value(legacy).expect("legacy payload");
    assert!(restored.session_id.is_none());
    assert!(restored.maximum_context_limit.is_none());
}

#[tokio::test]
async fn an_image_block_is_normalized_from_a_messages_response() {
    let body = serde_json::json!({
        "id": "msg-image",
        "content": [
            { "type": "text", "text": "Here is the image." },
            { "type": "image", "source": {
                "type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="
            } }
        ],
        "stop_reason": "end_turn"
    });
    let server = start(Reply::json(200, body)).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let outcome = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::AnthropicCompatible,
                Protocol::Messages,
            ),
            &ModelRequest::text("req-image-1", "task-1", "worker-1", "draw"),
            CancellationToken::new(),
        )
        .await
        .expect("request succeeds");
    assert!(matches!(
        &outcome.response.blocks[1],
        ResponseBlock::Image { media_type, data_base64, url }
            if media_type == "image/png"
                && data_base64.as_deref() == Some("iVBORw0KGgo=")
                && url.is_none()
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_requests_against_a_keep_alive_server() {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            std::thread::spawn(move || {
                let mut buffer = vec![0u8; 16384];
                loop {
                    let read = match stream.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(read) => read,
                    };
                    let _ = read;
                    let body = chat_reply().to_string();
                    let response = format!(
                        "HTTP/1.1 200 X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: keep-alive\r\n\r\n{body}",
                        body.len()
                    );
                    if stream.write_all(response.as_bytes()).is_err() {
                        break;
                    }
                    let _ = stream.flush();
                }
            });
        }
    });
    let base = format!("http://127.0.0.1:{port}/v1");
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let profile = profile(
        &base,
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    for index in 0..2 {
        let request = ModelRequest::text(&format!("req-ka-{index}"), "task-1", "worker-1", "hello");
        runtime
            .execute(&profile, &request, CancellationToken::new())
            .await
            .unwrap_or_else(|error| panic!("request {index} failed: {error}"));
    }
}

#[tokio::test]
async fn provenance_identity_binds_the_attempt_and_materializes_complete_lineage() {
    use nirman_domain::provider::{DeletionStatus, LocalRetentionClass, PromptClass};
    use nirman_provider::{ProvenanceLineage, ProvenanceLineageGap};

    let server = start(Reply::json(200, chat_reply())).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let mut request = ModelRequest::text("req-prov-1", "task-1", "worker-1", "hello");
    request.session_id = Some("session-1".into());
    request.trace_id = Some("trace-1".into());
    let profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    let outcome = runtime
        .execute(&profile, &request, CancellationToken::new())
        .await
        .expect("request succeeds");

    // The attempt and the provenance projection are the same record identity.
    assert_eq!(
        outcome.provenance.provenance_id(),
        outcome.attempt.provenance_id
    );
    let gaps = outcome.provenance.gaps();
    assert!(!gaps.contains(&ProvenanceLineageGap::SessionId));
    assert!(!gaps.contains(&ProvenanceLineageGap::CorrelationId));
    assert!(gaps.contains(&ProvenanceLineageGap::CausationId));

    let lineage = ProvenanceLineage {
        causation_id: Some("cause-1".into()),
        prompt_class: Some(PromptClass::Worker),
        prompt_contract_id: Some("prompt.worker".into()),
        prompt_contract_version: Some("1".into()),
        context_id: Some("ctx-1".into()),
        context_integrity_hash: Some("sha256:ctx".into()),
        provider_adapter_version: Some("1".into()),
        provider_context_envelope_ref: Some("envelope-1".into()),
        local_retention_class: Some(LocalRetentionClass::Project),
        plan_revision: Some("plan-3".into()),
        ..ProvenanceLineage::default()
    };
    let record = outcome
        .provenance
        .into_record(lineage)
        .expect("complete lineage materializes the record");

    assert_eq!(record.provenance_id, outcome.attempt.provenance_id);
    assert_eq!(record.logical_request_id, request.request_id);
    assert_eq!(record.task_id, "task-1");
    assert_eq!(record.worker_id, "worker-1");
    assert_eq!(record.session_id, "session-1");
    assert_eq!(record.correlation_id, "trace-1");
    assert_eq!(record.causation_id, "cause-1");
    assert_eq!(record.provider_profile_id, "profile-1");
    assert_eq!(record.model_id, "test-model");
    assert_eq!(record.provider_adapter_id, "chat-completions");
    assert_eq!(record.attempt_ids, vec![outcome.attempt.attempt_id.clone()]);
    assert_eq!(record.local_retention_class, LocalRetentionClass::Project);
    assert_eq!(record.deletion_status, DeletionStatus::Active);
    assert_eq!(record.privacy_classification, "project");
    assert_eq!(record.plan_revision.as_deref(), Some("plan-3"));
    assert_eq!(record.invalidation_dependency_refs, vec!["profile-1"]);
    assert_eq!(record.schema_version, "1");
    assert!(
        record.created_at.ends_with('Z') && record.created_at.contains('T'),
        "{}",
        record.created_at
    );
    assert!(
        record.updated_at.ends_with('Z') && record.updated_at.contains('T'),
        "{}",
        record.updated_at
    );
    assert_eq!(
        record.retry_equivalence_fingerprint,
        nirman_provider::client::request_fingerprint(&request)
    );
    assert_ne!(
        record.provider_neutral_request_hash, record.retry_equivalence_fingerprint,
        "the provider-neutral request hash and the retry fingerprint are distinct domains"
    );
    for hash in [
        &record.provider_neutral_request_hash,
        &record.retry_equivalence_fingerprint,
        &record.request_settings_hash,
    ] {
        assert_eq!(hash.len(), 16, "{hash}");
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()), "{hash}");
    }
    assert!(record.tool_schema_hash.is_none());
    assert!(record.structured_output_schema_hash.is_none());
}

#[test]
fn missing_lineage_is_a_typed_gap_not_a_filled_value() {
    use nirman_domain::provider::LocalRetentionClass;
    use nirman_provider::{ProvenanceLineage, ProvenanceLineageGap, ProvenanceProjection};

    let profile = profile(
        "https://api.example.test/v1",
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    let request = ModelRequest::text("req-gap-1", "task-1", "worker-1", "hello");
    let projection = ProvenanceProjection::derive(&profile, &request, "attempt-1", 0, 0);

    let gaps = projection.gaps();
    assert!(gaps.contains(&ProvenanceLineageGap::SessionId));
    assert!(gaps.contains(&ProvenanceLineageGap::CorrelationId));
    assert!(gaps.contains(&ProvenanceLineageGap::CausationId));
    // The request declares a privacy label, so that one field is sourced.
    assert!(!gaps.contains(&ProvenanceLineageGap::PrivacyClassification));

    let report = projection
        .into_record(ProvenanceLineage::default())
        .expect_err("incomplete lineage must not materialize a record");
    assert_eq!(report.provenance_id, projection.provenance_id());
    assert_eq!(report.gaps, gaps);
    assert!(report.to_string().contains("causationId"));

    // Supplying one field removes exactly that gap and no other.
    let partial = ProvenanceLineage {
        session_id: Some("session-1".into()),
        ..ProvenanceLineage::default()
    };
    let report = projection
        .into_record(partial)
        .expect_err("correlation is still missing");
    assert!(!report.gaps.contains(&ProvenanceLineageGap::SessionId));
    assert!(report.gaps.contains(&ProvenanceLineageGap::CorrelationId));

    let complete = ProvenanceLineage {
        session_id: Some("session-1".into()),
        correlation_id: Some("trace-1".into()),
        causation_id: Some("cause-1".into()),
        prompt_class: Some(nirman_domain::provider::PromptClass::Worker),
        prompt_contract_id: Some("prompt.worker".into()),
        prompt_contract_version: Some("1".into()),
        context_id: Some("ctx-1".into()),
        context_integrity_hash: Some("sha256:ctx".into()),
        provider_adapter_version: Some("1".into()),
        provider_context_envelope_ref: Some("envelope-1".into()),
        local_retention_class: Some(LocalRetentionClass::Project),
        ..ProvenanceLineage::default()
    };
    let record = projection
        .into_record(complete)
        .expect("complete lineage materializes");
    assert_eq!(record.provenance_id, projection.provenance_id());
    assert_eq!(record.created_at, "1970-01-01T00:00:00Z");
    assert_eq!(record.updated_at, "1970-01-01T00:00:00Z");
    assert_eq!(record.attempt_ids, vec!["attempt-1"]);
    assert_eq!(record.provider_adapter_id, "chat-completions");

    // Every required string is a real sourced value, never an empty placeholder.
    let value = serde_json::to_value(&record).expect("record json");
    for field in [
        "provenanceId",
        "logicalRequestId",
        "taskId",
        "workerId",
        "sessionId",
        "correlationId",
        "causationId",
        "promptContractId",
        "promptContractVersion",
        "contextId",
        "contextIntegrityHash",
        "providerProfileId",
        "modelId",
        "providerAdapterId",
        "providerAdapterVersion",
        "providerNeutralRequestHash",
        "retryEquivalenceFingerprint",
        "requestSettingsHash",
        "privacyClassification",
        "providerContextEnvelopeRef",
        "schemaVersion",
        "createdAt",
        "updatedAt",
    ] {
        assert!(
            !value[field].as_str().unwrap_or_default().is_empty(),
            "{field} must not be a placeholder"
        );
    }
}

#[tokio::test]
async fn a_request_cancelled_before_issue_creates_no_external_effect() {
    let server = start(Reply::json(200, chat_reply())).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let cancel = CancellationToken::new();
    cancel.cancel();

    let error = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &ModelRequest::text("req-pre-cancel", "task-1", "worker-1", "hello"),
            cancel,
        )
        .await
        .expect_err("a pre-cancelled request fails");

    assert!(matches!(error.failure, ProviderFailure::Cancelled));
    let attempt = error.attempt.expect("attempt recorded");
    assert_eq!(
        attempt.attempt_state.as_str(),
        "PREPARED",
        "cancellation before issuance leaves the attempt PREPARED (TA §24.6)"
    );
    assert!(
        error.effect.is_none(),
        "cancellation before issuance creates no external effect (TA §24.6)"
    );
    assert!(server.recorded().is_empty(), "nothing was sent");
}

#[tokio::test]
async fn cancellation_interrupts_a_pending_response_body() {
    let server = start(Reply::json(200, chat_reply()).hang_after_headers()).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let mut profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    profile.request_settings.timeout_seconds = 30;
    let cancel = CancellationToken::new();
    let token = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        token.cancel();
    });

    let started = std::time::Instant::now();
    let error = runtime
        .execute(
            &profile,
            &ModelRequest::text("req-body-cancel", "task-1", "worker-1", "hello"),
            cancel,
        )
        .await
        .expect_err("a cancelled body read fails");

    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "cancellation must not wait for the request timeout"
    );
    assert!(matches!(error.failure, ProviderFailure::Cancelled));
    assert_eq!(
        error.attempt.expect("attempt").attempt_state.as_str(),
        "CANCELLED"
    );
    let effect = error.effect.expect("an issued request has an effect");
    assert_eq!(
        effect.reconciliation_state.as_str(),
        "UNKNOWN",
        "the response body was lost, so the outcome is not known"
    );
}

#[tokio::test]
async fn the_transport_request_id_and_the_response_identity_are_distinct() {
    let server = start(Reply::json(200, chat_reply()).header("x-request-id", "req-header-1")).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let outcome = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &ModelRequest::text("req-ids-1", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect("request succeeds");

    assert_eq!(
        outcome.attempt.provider_request_id.as_deref(),
        Some("req-header-1"),
        "providerRequestId is the provider-issued request identifier (SCHEMAS §2.131)"
    );
    assert_eq!(
        outcome.attempt.response_id.as_deref(),
        Some("chatcmpl-1"),
        "responseId is the provider response identity"
    );
    assert!(
        outcome
            .usage
            .iter()
            .all(|record| record.provider_request_id == "req-header-1"),
        "UsageRecord.providerRequestId reuses the provider request identifier"
    );
}

#[tokio::test]
async fn a_gateway_timeout_is_an_unknown_effect() {
    let server = start(Reply::raw(504, "{\"error\":\"upstream timed out\"}")).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let error = runtime
        .execute(
            &profile(
                &server.base_url(),
                CompatibilityMode::OpenaiCompatible,
                Protocol::ChatCompletions,
            ),
            &ModelRequest::text("req-504", "task-1", "worker-1", "hello"),
            CancellationToken::new(),
        )
        .await
        .expect_err("504 fails");

    assert!(matches!(
        error.failure,
        ProviderFailure::TransportUnknown { .. }
    ));
    assert!(!error.failure.is_retryable());
    assert_eq!(
        error.attempt.expect("attempt").attempt_state.as_str(),
        "UNKNOWN"
    );
    let effect = error.effect.expect("effect");
    assert_eq!(effect.reconciliation_state.as_str(), "UNKNOWN");
    assert!(!effect.retry_permitted());
}

#[test]
fn the_request_fingerprint_binds_every_request_field() {
    let base = ModelRequest::text("req-fp", "task-1", "worker-1", "hello");
    let fingerprint = nirman_provider::client::request_fingerprint(&base);
    assert_eq!(
        fingerprint,
        nirman_provider::client::request_fingerprint(&base),
        "the fingerprint is deterministic"
    );

    let mut temperature = base.clone();
    temperature.temperature_optional = Some(0.9);
    let mut context_limit = base.clone();
    context_limit.maximum_context_limit = Some(8192);
    let mut reasoning = base.clone();
    reasoning.reasoning_settings = Some(reasoning_settings(ReasoningEffort::Deep));
    let mut tier = base.clone();
    tier.service_tier_optional = Some("priority".into());
    let mut privacy = base.clone();
    privacy.privacy_labels.push("restricted".into());

    for changed in [temperature, context_limit, reasoning, tier, privacy] {
        assert_ne!(
            fingerprint,
            nirman_provider::client::request_fingerprint(&changed),
            "a changed payload must not reuse the idempotency fingerprint"
        );
    }
}

#[test]
fn messages_moves_system_turns_into_the_system_parameter() {
    let profile = profile(
        "https://api.example.test/v1",
        CompatibilityMode::AnthropicCompatible,
        Protocol::Messages,
    );
    let mut request = ModelRequest::text("req-system-1", "task-1", "worker-1", "hi");
    request.system_instructions = Some("Top instruction.".into());
    request.messages_or_input_items = vec![
        serde_json::json!({ "role": "system", "content": "Inline system." }),
        serde_json::json!({ "role": "user", "content": "hello" }),
    ];

    let body = nirman_provider::normalize::build_body(&profile, &request);
    assert_eq!(
        body["system"], "Top instruction.\n\nInline system.",
        "a system turn is moved to the top-level system parameter, never dropped"
    );
    let messages = body["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");
}

#[tokio::test]
async fn object_shaped_tool_arguments_are_preserved() {
    let body = serde_json::json!({
        "id": "chatcmpl-tool",
        "choices": [{
            "message": {
                "role": "assistant",
                "content": null,
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": { "name": "read_file", "arguments": { "path": "a.txt" } }
                }]
            },
            "finish_reason": "tool_calls"
        }]
    });
    let server = start(Reply::json(200, body)).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let mut profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    profile.capabilities.push(Capability::ToolCalling);
    let mut request = ModelRequest::text("req-tool-args", "task-1", "worker-1", "read");
    request.tools = vec![tool_definition()];

    let outcome = runtime
        .execute(&profile, &request, CancellationToken::new())
        .await
        .expect("request succeeds");

    assert!(matches!(
        &outcome.response.blocks[0],
        ResponseBlock::ToolCall { arguments, .. } if arguments["path"] == "a.txt"
    ));
}

#[test]
fn a_streaming_chat_request_asks_for_streaming_and_usage() {
    let profile = profile(
        "https://api.example.test/v1",
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    let mut request = ModelRequest::text("req-stream-1", "task-1", "worker-1", "hi");
    request.stream = true;
    request.service_tier_optional = Some("priority".into());

    let body = nirman_provider::normalize::build_body(&profile, &request);
    assert_eq!(body["stream"], true);
    assert_eq!(body["stream_options"]["include_usage"], true);
    assert_eq!(body["service_tier"], "priority");
}

#[test]
fn a_responses_background_request_is_marked_background() {
    let profile = profile(
        "https://api.example.test/v1",
        CompatibilityMode::OpenaiCompatible,
        Protocol::Responses,
    );
    let mut request = ModelRequest::text("req-bg-1", "task-1", "worker-1", "hi");
    request.provider_background_optional = Some("background".into());

    let body = nirman_provider::normalize::build_body(&profile, &request);
    assert_eq!(body["background"], true);
    assert_eq!(body["input"][0]["role"], "user");
}

#[test]
fn a_chat_refusal_is_preserved_as_text() {
    let profile = profile(
        "https://api.example.test/v1",
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    let request = ModelRequest::text("req-refusal-1", "task-1", "worker-1", "hi");
    let body = serde_json::json!({
        "id": "chatcmpl-refusal",
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "content": null,
                "refusal": "I cannot assist with that."
            },
            "finish_reason": "stop"
        }]
    });

    let response = nirman_provider::parse_success(&profile, &request, &body, 1)
        .expect("a refusal is a response, not a parse failure");
    assert_eq!(response.text(), "I cannot assist with that.");
}

const CHAT_STREAM: &str = concat!(
    "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Hel\"}}]}\n\n",
    "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"lo\"}}]}\n\n",
    "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
    "data: {\"id\":\"chat-1\",\"choices\":[],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":2}}\n\n",
    "data: [DONE]\n\n",
);

#[tokio::test]
async fn a_streaming_request_is_normalized_into_a_complete_response() {
    let server =
        start(Reply::raw(200, CHAT_STREAM).header("content-type", "text/event-stream")).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    let mut request = ModelRequest::text("req-stream-2", "task-1", "worker-1", "hi");
    request.stream = true;

    let outcome = runtime
        .execute_stream(&profile, &request, CancellationToken::new())
        .await
        .expect("stream succeeds");

    assert_eq!(outcome.response.text(), "Hello");
    assert_eq!(outcome.response.usage.input_tokens, Some(4));
    assert_eq!(outcome.attempt.attempt_state, AttemptState::Completed);
    assert!(
        outcome
            .events
            .windows(2)
            .all(|pair| pair[1].sequence == pair[0].sequence + 1),
        "the event sequence is contiguous"
    );
    let recorded = server.recorded();
    assert_eq!(recorded.len(), 1);
    assert_eq!(
        recorded[0].header("accept").as_deref(),
        Some("text/event-stream")
    );
    let body: serde_json::Value = serde_json::from_str(&recorded[0].body).expect("json body");
    assert_eq!(body["stream"], true);
}

#[tokio::test]
async fn a_truncated_stream_is_a_typed_failure_not_a_partial_response() {
    let truncated = concat!(
        "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call-1\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"pa\"}}]}}]}\n\n",
        "data: {\"id\":\"chat-1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
    );
    let server =
        start(Reply::raw(200, truncated).header("content-type", "text/event-stream")).await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let mut profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    profile.capabilities.push(Capability::ToolCalling);
    let mut request = ModelRequest::text("req-stream-3", "task-1", "worker-1", "read");
    request.stream = true;
    request.tools = vec![tool_definition()];

    let error = runtime
        .execute_stream(&profile, &request, CancellationToken::new())
        .await
        .expect_err("a truncated stream must not be a response");
    assert!(
        matches!(error.failure, ProviderFailure::InvalidResponse { .. }),
        "{:?}",
        error.failure
    );
    assert_eq!(
        error.attempt.expect("attempt").attempt_state,
        AttemptState::Failed
    );
}

#[tokio::test]
async fn a_stream_cancelled_after_issuance_has_an_unknown_effect() {
    let server = start(
        Reply::raw(200, "")
            .header("content-type", "text/event-stream")
            .hang_after_headers(),
    )
    .await;
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let profile = profile(
        &server.base_url(),
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    let mut request = ModelRequest::text("req-stream-4", "task-1", "worker-1", "hi");
    request.stream = true;
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        trigger.cancel();
    });

    let error = runtime
        .execute_stream(&profile, &request, cancel)
        .await
        .expect_err("cancelled");
    assert!(matches!(error.failure, ProviderFailure::Cancelled));
    assert_eq!(
        error.attempt.expect("attempt").attempt_state,
        AttemptState::Cancelled
    );
    let effect = error
        .effect
        .expect("an issued request has an effect record");
    assert_eq!(
        effect.reconciliation_state,
        nirman_domain::effects::ReconciliationState::Unknown,
        "transport cancellation is never proof the provider did no work"
    );
}

#[tokio::test]
async fn execute_refuses_a_streaming_request_and_points_at_execute_stream() {
    let runtime = ProviderRuntime::new(store()).expect("runtime");
    let profile = profile(
        "https://api.example.test/v1",
        CompatibilityMode::OpenaiCompatible,
        Protocol::ChatCompletions,
    );
    let mut request = ModelRequest::text("req-stream-5", "task-1", "worker-1", "hi");
    request.stream = true;
    let error = runtime
        .execute(&profile, &request, CancellationToken::new())
        .await
        .expect_err("streaming has its own path");
    assert!(error.failure.detail().contains("execute_stream"));
}

#[test]
fn a_responses_refusal_part_is_preserved_as_text() {
    let profile = profile(
        "https://api.example.test/v1",
        CompatibilityMode::OpenaiCompatible,
        Protocol::Responses,
    );
    let request = ModelRequest::text("req-refusal-2", "task-1", "worker-1", "hi");
    let body = serde_json::json!({
        "id": "resp-refusal",
        "output": [{
            "type": "message",
            "role": "assistant",
            "content": [{ "type": "refusal", "refusal": "I cannot assist with that." }]
        }],
        "status": "completed"
    });

    let response = nirman_provider::parse_success(&profile, &request, &body, 1)
        .expect("a refusal is a response, not a parse failure");
    assert_eq!(response.text(), "I cannot assist with that.");
}
