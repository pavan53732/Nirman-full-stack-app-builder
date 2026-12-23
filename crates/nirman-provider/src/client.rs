//! The provider runtime: one authenticated request, normalized, timed, and
//! classified (M3 work items 3-7; TA §48.2, §48.3).
//!
//! The runtime holds the credential store, never a secret. A secret is read at
//! issue time and is used only for the outbound header and for redaction of the
//! response excerpt. No failure detail, attempt record, usage record, or effect
//! record can contain it.
//!
//! The runtime returns an uncertain outcome as an `ExternalEffectRecord` in
//! `ReconciliationState::Unknown`; it does not reconcile it. The supervisor
//! owns the durable write of that record before the network call and the later
//! `UNKNOWN -> RECONCILING -> RESOLVED` lifecycle (TA §24.6, §36.4), which this
//! crate cannot observe.

use crate::credential::{CredentialError, CredentialStore, Secret, redact};
use crate::normalize;
use crate::provenance::{ProvenanceProjection, rfc3339_from_epoch_seconds};
use crate::request::ModelRequest;
use crate::stream::{ModelEvent, StreamAccumulator, StreamNormalizer};
use nirman_domain::attempt::{AttemptState, ProviderRequestAttempt, RetryReason};
use nirman_domain::effects::{ExternalEffectRecord, ReconciliationState, RequestState};
use nirman_domain::provider::{
    AttributionStatus, Capability, CircuitState, ProfileDefect, ProviderFailure, ProviderProfile,
    ProviderStatus, RESOURCE_INPUT_TOKENS, RESOURCE_OUTPUT_TOKENS, UsageRecord,
};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio_util::sync::CancellationToken;

/// The maximum number of response bytes retained for a failure detail.
const EXCERPT_LIMIT: usize = 512;

/// The successful result of one provider request.
#[derive(Debug, Clone)]
pub struct ExecutionOutcome {
    /// The normalized response.
    pub response: nirman_domain::provider::NormalizedResponse,
    /// The usage records produced by the request.
    pub usage: Vec<UsageRecord>,
    /// The durable attempt record.
    pub attempt: ProviderRequestAttempt,
    /// The provider-layer projection of the TA §24.4 provenance record. Its
    /// identity is the attempt's `provenanceId`; the supervisor completes and
    /// persists the record.
    pub provenance: ProvenanceProjection,
    /// The external effect record. The supervisor persists it durably before
    /// issuance and owns its reconciliation.
    pub effect: ExternalEffectRecord,
}

/// The successful result of one streaming provider request.
#[derive(Debug, Clone)]
pub struct StreamingOutcome {
    /// The canonical event sequence, for the supervisor to persist durably.
    pub events: Vec<ModelEvent>,
    /// The complete normalized response assembled from the events.
    pub response: nirman_domain::provider::NormalizedResponse,
    /// The usage records produced by the request.
    pub usage: Vec<UsageRecord>,
    /// The durable attempt record.
    pub attempt: ProviderRequestAttempt,
    /// The provider-layer projection of the provenance record.
    pub provenance: ProvenanceProjection,
    /// The external effect record.
    pub effect: ExternalEffectRecord,
}

/// A failed provider request, with the durable records it produced.
#[derive(Debug)]
pub struct ProviderError {
    /// The classified failure.
    pub failure: ProviderFailure,
    /// The attempt record, absent only when the request was never prepared.
    pub attempt: Option<ProviderRequestAttempt>,
    /// The external effect record, absent only when nothing was issued. An
    /// `UNKNOWN` outcome is returned as `ReconciliationState::Unknown`; the
    /// supervisor owns resolving it.
    pub effect: Option<ExternalEffectRecord>,
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.failure)
    }
}

impl From<CredentialError> for ProviderFailure {
    fn from(error: CredentialError) -> Self {
        ProviderFailure::Configuration {
            detail: format!("credential reference unusable: {error}"),
        }
    }
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// The operational state the runtime has observed for one provider profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ProviderHealth {
    status: ProviderStatus,
    circuit_state: CircuitState,
}

/// The provider runtime.
pub struct ProviderRuntime<C: CredentialStore> {
    store: C,
    http: reqwest::Client,
    health: Mutex<HashMap<String, ProviderHealth>>,
}

impl<C: CredentialStore> ProviderRuntime<C> {
    /// Build a runtime over a credential store.
    pub fn new(store: C) -> Result<Self, ProviderFailure> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|error| ProviderFailure::Configuration {
                detail: format!("HTTP client could not be built: {error}"),
            })?;
        Ok(Self {
            store,
            http,
            health: Mutex::new(HashMap::new()),
        })
    }

    /// The credential store, for profile setup.
    pub fn store(&self) -> &C {
        &self.store
    }

    /// The last observed provider status for a profile, if it was exercised.
    pub fn provider_status(&self, profile_id: &str) -> Option<ProviderStatus> {
        self.health
            .lock()
            .expect("provider health mutex")
            .get(profile_id)
            .map(|health| health.status)
    }

    /// The circuit state for a profile. It is `CLOSED` until an outcome opens
    /// it (BS §5.7.5a).
    pub fn circuit_state(&self, profile_id: &str) -> CircuitState {
        self.health
            .lock()
            .expect("provider health mutex")
            .get(profile_id)
            .map(|health| health.circuit_state)
            .unwrap_or(CircuitState::Closed)
    }

    fn record_health(&self, profile_id: &str, status: ProviderStatus, circuit_state: CircuitState) {
        self.health.lock().expect("provider health mutex").insert(
            profile_id.to_string(),
            ProviderHealth {
                status,
                circuit_state,
            },
        );
    }

    /// Applies the status and circuit transition a failure implies.
    ///
    /// An authentication failure enters the provider-blocked state (TA §48.3),
    /// so later requests are refused until a probe succeeds. A caller
    /// cancellation changes nothing. Any other failure degrades the status and
    /// re-opens a circuit that was being probed.
    fn observe_failure(&self, profile_id: &str, failure: &ProviderFailure) {
        if matches!(failure, ProviderFailure::Cancelled) {
            return;
        }
        let current = self.circuit_state(profile_id);
        let (status, circuit_state) = match failure {
            ProviderFailure::Authentication { .. } => {
                (ProviderStatus::Unavailable, CircuitState::Open)
            }
            _ => (
                ProviderStatus::Degraded,
                if current == CircuitState::HalfOpen {
                    CircuitState::Open
                } else {
                    current
                },
            ),
        };
        self.record_health(profile_id, status, circuit_state);
    }

    /// The checks every provider request passes before anything is issued.
    ///
    /// The profile is validated first, so a malformed profile never reaches the
    /// network, and the credential is read only after every structural check.
    #[allow(clippy::result_large_err)]
    fn preflight(
        &self,
        profile: &ProviderProfile,
        request: &ModelRequest,
    ) -> Result<Secret, ProviderError> {
        if let Err(defect) = validate_runtime_profile(profile) {
            return Err(ProviderError {
                failure: ProviderFailure::Configuration {
                    detail: format!("provider profile rejected: {}", defect.code()),
                },
                attempt: None,
                effect: None,
            });
        }
        if !profile.enabled {
            return Err(ProviderError {
                failure: ProviderFailure::Configuration {
                    detail: "provider profile is disabled".to_string(),
                },
                attempt: None,
                effect: None,
            });
        }
        let circuit_state = self.circuit_state(&profile.provider_profile_id);
        if profile.provider_circuit_state == CircuitState::Open
            || circuit_state == CircuitState::Open
        {
            return Err(ProviderError {
                failure: ProviderFailure::Configuration {
                    detail: format!(
                        "provider circuit is open for {}",
                        profile.provider_profile_id
                    ),
                },
                attempt: None,
                effect: None,
            });
        }
        let secret = self
            .store
            .get(&profile.api_key_secret_ref)
            .map_err(|error| ProviderError {
                failure: error.into(),
                attempt: None,
                effect: None,
            })?;
        if request.response_schema_optional.is_some()
            && !profile.supports(Capability::StructuredOutput)
        {
            return Err(ProviderError {
                failure: ProviderFailure::Configuration {
                    detail: "profile does not declare structured_output".to_string(),
                },
                attempt: None,
                effect: None,
            });
        }
        if !request.tools.is_empty() && !profile.supports(Capability::ToolCalling) {
            return Err(ProviderError {
                failure: ProviderFailure::Configuration {
                    detail: "profile does not declare tool_calling".to_string(),
                },
                attempt: None,
                effect: None,
            });
        }
        let needs_vision = request.modalities.iter().any(|modality| {
            let modality = modality.to_ascii_lowercase();
            modality.contains("image") || modality == "vision"
        });
        if needs_vision && !profile.supports(Capability::Vision) {
            return Err(ProviderError {
                failure: ProviderFailure::Configuration {
                    detail: "profile does not declare vision".to_string(),
                },
                attempt: None,
                effect: None,
            });
        }
        Ok(secret)
    }

    /// Issue one authenticated request.
    ///
    /// The profile is validated first, so a malformed profile never reaches the
    /// network. `cancel` is honoured while the request is in flight, and the
    /// profile timeout bounds the whole exchange.
    // The error carries the typed failure plus the durable attempt and effect
    // identities. Boxing it would ripple through every provider caller and the
    // supervisor's error mapping for no measurable gain.
    #[allow(clippy::result_large_err)]
    pub async fn execute(
        &self,
        profile: &ProviderProfile,
        request: &ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ExecutionOutcome, ProviderError> {
        let secret = self.preflight(profile, request)?;

        let attempt_id = deterministic_uuid(&format!("{}:attempt:1", request.request_id));
        let effect_id = format!("{}-effect-1", request.request_id);
        let started_at = now_epoch();
        let model_id = if request.model_id.is_empty() {
            profile.model_id.clone()
        } else {
            request.model_id.clone()
        };

        if request.stream {
            return Err(ProviderError {
                failure: ProviderFailure::Configuration {
                    detail: "a streaming request is issued through execute_stream".to_string(),
                },
                attempt: None,
                effect: None,
            });
        }

        let url = format!(
            "{}{}",
            profile.base_url.trim_end_matches('/'),
            normalize::endpoint(profile)
        );
        let body = normalize::build_body(profile, request);
        let timeout_ms = profile
            .request_settings
            .timeout_seconds
            .saturating_mul(1000);
        let timeout = Duration::from_secs(profile.request_settings.timeout_seconds);
        let started = Instant::now();

        let mut builder = self
            .http
            .post(&url)
            .header("content-type", "application/json")
            .json(&body);
        builder = match profile.compatibility_mode {
            nirman_domain::provider::CompatibilityMode::OpenaiCompatible => {
                builder.bearer_auth(secret.expose())
            }
            nirman_domain::provider::CompatibilityMode::AnthropicCompatible => builder
                .header("x-api-key", secret.expose())
                .header("anthropic-version", "2023-06-01"),
        };

        // A cancellation that already fired cannot have issued the request:
        // the attempt stays PREPARED and no external effect exists (TA §24.6).
        if cancel.is_cancelled() {
            return Err(ProviderError {
                failure: ProviderFailure::Cancelled,
                attempt: Some(ProviderRequestAttempt {
                    attempt_id,
                    provenance_id: provenance_identity(request),
                    logical_request_id: request.request_id.clone(),
                    attempt_number: 1,
                    retry_reason: RetryReason::Initial,
                    provider_profile_id: profile.provider_profile_id.clone(),
                    model_id,
                    external_effect_id: effect_id,
                    model_request_id: request.request_id.clone(),
                    provider_request_id: None,
                    background_operation_id: None,
                    usage_record_ids: Vec::new(),
                    response_id: None,
                    attempt_state: AttemptState::Prepared,
                    terminal_model_event_ref: None,
                    reconciliation_evidence_refs: Vec::new(),
                    started_at,
                    completed_at: Some(now_epoch()),
                }),
                effect: None,
            });
        }

        let send = builder.send();
        let exchanged = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(SendFailure::Cancelled),
            result = tokio::time::timeout(timeout, send) => match result {
                Err(_) => Err(SendFailure::Timeout),
                Ok(Err(error)) => {
                    // Only a failure to establish the connection proves the
                    // provider never saw the request. Anything after that may
                    // already have had an external effect.
                    let may_have_been_sent = !error.is_connect();
                    Err(SendFailure::Transport {
                        detail: error.to_string(),
                        may_have_been_sent,
                    })
                }
                Ok(Ok(response)) => Ok(response),
            },
        };

        let latency_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let response = match exchanged {
            Ok(response) => response,
            Err(failure) => {
                let (provider_failure, state, request_state) =
                    classify_send_failure(failure, timeout_ms, &secret);
                return Err(self.record_failure(
                    profile,
                    request,
                    &attempt_id,
                    &effect_id,
                    &model_id,
                    started_at,
                    provider_failure,
                    state,
                    request_state,
                    None,
                ));
            }
        };

        let status = response.status();
        let retry_after_ms = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok())
            .map(|seconds| seconds.saturating_mul(1000));
        let header_request_id = ["x-request-id", "request-id"].iter().find_map(|name| {
            response
                .headers()
                .get(*name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        });
        let remaining = timeout.saturating_sub(started.elapsed());
        let body = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(SendFailure::Cancelled),
            result = tokio::time::timeout(remaining, response.text()) => match result {
                Err(_) => Err(SendFailure::Timeout),
                Ok(Err(error)) => {
                    // The request was sent and answered; losing the body leaves
                    // the external effect unknown, never a known failure.
                    Err(SendFailure::Transport {
                        detail: error.to_string(),
                        may_have_been_sent: true,
                    })
                }
                Ok(Ok(text)) => Ok(text),
            },
        };
        let text = match body {
            Ok(text) => text,
            Err(failure) => {
                let (provider_failure, state, request_state) =
                    classify_send_failure(failure, timeout_ms, &secret);
                return Err(self.record_failure(
                    profile,
                    request,
                    &attempt_id,
                    &effect_id,
                    &model_id,
                    started_at,
                    provider_failure,
                    state,
                    request_state,
                    None,
                ));
            }
        };
        let redacted_text = redact(&text, &[secret.expose()]);

        if !status.is_success() {
            let excerpt: String = redacted_text.chars().take(EXCERPT_LIMIT).collect();
            let (failure, request_state, attempt_state) =
                http_status_failure(status.as_u16(), retry_after_ms, excerpt);
            return Err(self.record_failure(
                profile,
                request,
                &attempt_id,
                &effect_id,
                &model_id,
                started_at,
                failure,
                attempt_state,
                request_state,
                header_request_id,
            ));
        }

        let parsed: serde_json::Value = match serde_json::from_str(&redacted_text) {
            Ok(value) => value,
            Err(error) => {
                return Err(self.record_failure(
                    profile,
                    request,
                    &attempt_id,
                    &effect_id,
                    &model_id,
                    started_at,
                    ProviderFailure::InvalidResponse {
                        detail: format!("response body is not valid JSON: {error}"),
                    },
                    AttemptState::Failed,
                    RequestState::Acknowledged,
                    header_request_id.clone(),
                ));
            }
        };

        // A 200 can still carry a provider-declared failure, for example an
        // `error` object or the Responses API's `status: "failed"`.
        if let Some(failure) = provider_declared_failure(&parsed) {
            return Err(self.record_failure(
                profile,
                request,
                &attempt_id,
                &effect_id,
                &model_id,
                started_at,
                failure,
                AttemptState::Failed,
                RequestState::Acknowledged,
                header_request_id.clone(),
            ));
        }

        let response = match normalize::parse_success(profile, request, &parsed, latency_ms) {
            Ok(response) => response,
            Err(failure) => {
                return Err(self.record_failure(
                    profile,
                    request,
                    &attempt_id,
                    &effect_id,
                    &model_id,
                    started_at,
                    failure,
                    AttemptState::Failed,
                    RequestState::Acknowledged,
                    header_request_id.clone(),
                ));
            }
        };

        self.record_health(
            &profile.provider_profile_id,
            ProviderStatus::Authenticated,
            CircuitState::Closed,
        );
        let completed_at = now_epoch();
        let provenance =
            ProvenanceProjection::derive(profile, request, &attempt_id, started_at, completed_at);
        // The provider-issued request identifier comes from the transport
        // header when the provider sends one; the body identity is the
        // response identity and stays in `responseId` (SCHEMAS §2.131).
        let provider_request_id =
            header_request_id.or_else(|| response.provider_request_id.clone());
        let usage = build_usage(&response, request, provider_request_id.as_deref());
        let usage_ids: Vec<String> = usage.iter().map(|record| record.usage_id.clone()).collect();
        let attempt = ProviderRequestAttempt {
            provenance_id: provenance.provenance_id().to_string(),
            attempt_id,
            logical_request_id: request.request_id.clone(),
            attempt_number: 1,
            retry_reason: RetryReason::Initial,
            provider_profile_id: profile.provider_profile_id.clone(),
            model_id: model_id.clone(),
            external_effect_id: effect_id.clone(),
            model_request_id: request.request_id.clone(),
            provider_request_id,
            background_operation_id: None,
            usage_record_ids: usage_ids,
            response_id: response.provider_request_id.clone(),
            attempt_state: AttemptState::Completed,
            terminal_model_event_ref: None,
            reconciliation_evidence_refs: Vec::new(),
            started_at,
            completed_at: Some(completed_at),
        };
        let (authority_grant_id, idempotency_key) = effect_identity(request);
        let effect = ExternalEffectRecord {
            effect_id,
            operation_type: "provider_request".to_string(),
            target_identity: format!("{}:{}", profile.provider_profile_id, model_id),
            request_fingerprint: request_fingerprint(request),
            authority_grant_id: Some(authority_grant_id),
            idempotency_key: Some(idempotency_key),
            request_state: RequestState::Acknowledged,
            response_reference: response.provider_request_id.clone(),
            compensation_plan: None,
            compensation_state: None,
            local_transaction_id: None,
            reconciliation_state: ReconciliationState::KnownSuccess,
        };
        Ok(ExecutionOutcome {
            response,
            usage,
            attempt,
            provenance,
            effect,
        })
    }

    /// Issue one authenticated streaming request and normalize every event.
    ///
    /// Fragmented provider deltas are assembled into one complete response. A
    /// stream that ends without a terminal event, or with a truncated tool
    /// call, is a typed failure: partial content is never returned as a
    /// response. The canonical event sequence is returned for the supervisor
    /// to persist durably; this runtime does not write it.
    #[allow(clippy::result_large_err)]
    pub async fn execute_stream(
        &self,
        profile: &ProviderProfile,
        request: &ModelRequest,
        cancel: CancellationToken,
    ) -> Result<StreamingOutcome, ProviderError> {
        if !request.stream {
            return Err(ProviderError {
                failure: ProviderFailure::Configuration {
                    detail: "execute_stream requires a request with stream enabled".to_string(),
                },
                attempt: None,
                effect: None,
            });
        }
        let secret = self.preflight(profile, request)?;
        let attempt_id = deterministic_uuid(&format!("{}:attempt:1", request.request_id));
        let effect_id = format!("{}-effect-1", request.request_id);
        let started_at = now_epoch();
        let created_at = rfc3339_from_epoch_seconds(started_at);
        let model_id = if request.model_id.is_empty() {
            profile.model_id.clone()
        } else {
            request.model_id.clone()
        };
        let url = format!(
            "{}{}",
            profile.base_url.trim_end_matches('/'),
            normalize::endpoint(profile)
        );
        let body = normalize::build_body(profile, request);
        let timeout_ms = profile
            .request_settings
            .timeout_seconds
            .saturating_mul(1000);
        let timeout = Duration::from_secs(profile.request_settings.timeout_seconds);
        let started = Instant::now();

        let mut builder = self
            .http
            .post(&url)
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .json(&body);
        builder = match profile.compatibility_mode {
            nirman_domain::provider::CompatibilityMode::OpenaiCompatible => {
                builder.bearer_auth(secret.expose())
            }
            nirman_domain::provider::CompatibilityMode::AnthropicCompatible => builder
                .header("x-api-key", secret.expose())
                .header("anthropic-version", "2023-06-01"),
        };

        // A cancellation that already fired cannot have issued the request.
        if cancel.is_cancelled() {
            return Err(ProviderError {
                failure: ProviderFailure::Cancelled,
                attempt: Some(ProviderRequestAttempt {
                    attempt_id,
                    provenance_id: provenance_identity(request),
                    logical_request_id: request.request_id.clone(),
                    attempt_number: 1,
                    retry_reason: RetryReason::Initial,
                    provider_profile_id: profile.provider_profile_id.clone(),
                    model_id,
                    external_effect_id: effect_id,
                    model_request_id: request.request_id.clone(),
                    provider_request_id: None,
                    background_operation_id: None,
                    usage_record_ids: Vec::new(),
                    response_id: None,
                    attempt_state: AttemptState::Prepared,
                    terminal_model_event_ref: None,
                    reconciliation_evidence_refs: Vec::new(),
                    started_at,
                    completed_at: Some(now_epoch()),
                }),
                effect: None,
            });
        }

        let send = builder.send();
        let exchanged = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(SendFailure::Cancelled),
            result = tokio::time::timeout(timeout, send) => match result {
                Err(_) => Err(SendFailure::Timeout),
                Ok(Err(error)) => {
                    let may_have_been_sent = !error.is_connect();
                    Err(SendFailure::Transport {
                        detail: error.to_string(),
                        may_have_been_sent,
                    })
                }
                Ok(Ok(response)) => Ok(response),
            },
        };
        let mut response = match exchanged {
            Ok(response) => response,
            Err(failure) => {
                let (provider_failure, state, request_state) =
                    classify_send_failure(failure, timeout_ms, &secret);
                return Err(self.record_failure(
                    profile,
                    request,
                    &attempt_id,
                    &effect_id,
                    &model_id,
                    started_at,
                    provider_failure,
                    state,
                    request_state,
                    None,
                ));
            }
        };

        let status = response.status();
        let retry_after_ms = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok())
            .map(|seconds| seconds.saturating_mul(1000));
        let header_request_id = ["x-request-id", "request-id"].iter().find_map(|name| {
            response
                .headers()
                .get(*name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        });

        if !status.is_success() {
            let remaining = timeout.saturating_sub(started.elapsed());
            let text = match tokio::time::timeout(remaining, response.text()).await {
                Ok(Ok(text)) => text,
                _ => String::new(),
            };
            let excerpt: String = redact(&text, &[secret.expose()])
                .chars()
                .take(EXCERPT_LIMIT)
                .collect();
            let (failure, request_state, attempt_state) =
                http_status_failure(status.as_u16(), retry_after_ms, excerpt);
            return Err(self.record_failure(
                profile,
                request,
                &attempt_id,
                &effect_id,
                &model_id,
                started_at,
                failure,
                attempt_state,
                request_state,
                header_request_id,
            ));
        }

        let mut normalizer = StreamNormalizer::new(profile, &request.request_id, &created_at);
        let mut accumulator = StreamAccumulator::new(request, profile);
        let mut events: Vec<ModelEvent> = Vec::new();
        let mut terminal_observed = false;

        loop {
            let remaining = timeout.saturating_sub(started.elapsed());
            let chunk = tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    if accumulator.is_terminal() {
                        break;
                    }
                    return Err(self.record_failure(
                        profile, request, &attempt_id, &effect_id, &model_id, started_at,
                        ProviderFailure::Cancelled, AttemptState::Cancelled, RequestState::Sent,
                        header_request_id.clone(),
                    ));
                }
                result = tokio::time::timeout(remaining, response.chunk()) => match result {
                    Err(_) => {
                        // A complete terminal event already received is not
                        // lost to a provider that keeps the socket open.
                        if accumulator.is_terminal() {
                            break;
                        }
                        return Err(self.record_failure(
                            profile, request, &attempt_id, &effect_id, &model_id, started_at,
                            ProviderFailure::Timeout { timeout_ms }, AttemptState::Unknown,
                            RequestState::Sent, header_request_id.clone(),
                        ));
                    }
                    Ok(Err(error)) => {
                        if accumulator.is_terminal() {
                            break;
                        }
                        return Err(self.record_failure(
                            profile, request, &attempt_id, &effect_id, &model_id, started_at,
                            ProviderFailure::TransportUnknown {
                                detail: redact(&error.to_string(), &[secret.expose()]),
                            },
                            AttemptState::Unknown, RequestState::Sent,
                            header_request_id.clone(),
                        ));
                    }
                    Ok(Ok(chunk)) => chunk,
                },
            };
            let Some(bytes) = chunk else { break };
            let text = String::from_utf8_lossy(&bytes);
            let normalized = match normalizer.push_chunk(&text) {
                Ok(normalized) => normalized,
                Err(failure) => {
                    return Err(self.record_failure(
                        profile,
                        request,
                        &attempt_id,
                        &effect_id,
                        &model_id,
                        started_at,
                        failure,
                        AttemptState::Failed,
                        RequestState::Acknowledged,
                        header_request_id.clone(),
                    ));
                }
            };
            if let Err(failure) = observe_all(&mut accumulator, &mut events, normalized) {
                return Err(self.record_failure(
                    profile,
                    request,
                    &attempt_id,
                    &effect_id,
                    &model_id,
                    started_at,
                    failure,
                    AttemptState::Failed,
                    RequestState::Acknowledged,
                    header_request_id.clone(),
                ));
            }
            if accumulator.is_terminal() {
                terminal_observed = true;
            }
            if normalizer.is_done() && terminal_observed {
                break;
            }
        }

        let trailing = match normalizer.finish() {
            Ok(trailing) => trailing,
            Err(failure) => {
                return Err(self.record_failure(
                    profile,
                    request,
                    &attempt_id,
                    &effect_id,
                    &model_id,
                    started_at,
                    failure,
                    AttemptState::Failed,
                    RequestState::Acknowledged,
                    header_request_id,
                ));
            }
        };
        if let Err(failure) = observe_all(&mut accumulator, &mut events, trailing) {
            return Err(self.record_failure(
                profile,
                request,
                &attempt_id,
                &effect_id,
                &model_id,
                started_at,
                failure,
                AttemptState::Failed,
                RequestState::Acknowledged,
                header_request_id,
            ));
        }

        let latency_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let provider_request_id = header_request_id
            .clone()
            .or_else(|| accumulator.provider_request_id().map(str::to_string));
        let response = match accumulator.finish(latency_ms) {
            Ok(response) => response,
            Err(failure) => {
                let (attempt_state, request_state) = match failure {
                    ProviderFailure::TransportUnknown { .. } | ProviderFailure::Timeout { .. } => {
                        (AttemptState::Unknown, RequestState::Sent)
                    }
                    ProviderFailure::Cancelled => (AttemptState::Cancelled, RequestState::Sent),
                    _ => (AttemptState::Failed, RequestState::Acknowledged),
                };
                return Err(self.record_failure(
                    profile,
                    request,
                    &attempt_id,
                    &effect_id,
                    &model_id,
                    started_at,
                    failure,
                    attempt_state,
                    request_state,
                    header_request_id,
                ));
            }
        };

        self.record_health(
            &profile.provider_profile_id,
            ProviderStatus::Authenticated,
            CircuitState::Closed,
        );
        let completed_at = now_epoch();
        let provenance =
            ProvenanceProjection::derive(profile, request, &attempt_id, started_at, completed_at);
        let usage = build_usage(&response, request, provider_request_id.as_deref());
        let usage_ids: Vec<String> = usage.iter().map(|record| record.usage_id.clone()).collect();
        let attempt = ProviderRequestAttempt {
            provenance_id: provenance.provenance_id().to_string(),
            attempt_id,
            logical_request_id: request.request_id.clone(),
            attempt_number: 1,
            retry_reason: RetryReason::Initial,
            provider_profile_id: profile.provider_profile_id.clone(),
            model_id: model_id.clone(),
            external_effect_id: effect_id.clone(),
            model_request_id: request.request_id.clone(),
            provider_request_id,
            background_operation_id: None,
            usage_record_ids: usage_ids,
            response_id: response.provider_request_id.clone(),
            attempt_state: AttemptState::Completed,
            // The durable event identity is assigned by the supervisor's event
            // store, which this runtime cannot observe (TA §24.6).
            terminal_model_event_ref: None,
            reconciliation_evidence_refs: Vec::new(),
            started_at,
            completed_at: Some(completed_at),
        };
        let (authority_grant_id, idempotency_key) = effect_identity(request);
        let effect = ExternalEffectRecord {
            effect_id,
            operation_type: "provider_request".to_string(),
            target_identity: format!("{}:{}", profile.provider_profile_id, model_id),
            request_fingerprint: request_fingerprint(request),
            authority_grant_id: Some(authority_grant_id),
            idempotency_key: Some(idempotency_key),
            request_state: RequestState::Acknowledged,
            response_reference: response.provider_request_id.clone(),
            compensation_plan: None,
            compensation_state: None,
            local_transaction_id: None,
            reconciliation_state: ReconciliationState::KnownSuccess,
        };
        Ok(StreamingOutcome {
            events,
            response,
            usage,
            attempt,
            provenance,
            effect,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn record_failure(
        &self,
        profile: &ProviderProfile,
        request: &ModelRequest,
        attempt_id: &str,
        effect_id: &str,
        model_id: &str,
        started_at: u64,
        failure: ProviderFailure,
        attempt_state: AttemptState,
        request_state: RequestState,
        provider_request_id: Option<String>,
    ) -> ProviderError {
        self.observe_failure(&profile.provider_profile_id, &failure);
        let reconciliation_state = match request_state {
            RequestState::Sent | RequestState::Unknown => ReconciliationState::Unknown,
            RequestState::NotSent | RequestState::Acknowledged | RequestState::Failed => {
                ReconciliationState::KnownFailure
            }
        };
        let (authority_grant_id, idempotency_key) = effect_identity(request);
        ProviderError {
            attempt: Some(ProviderRequestAttempt {
                attempt_id: attempt_id.to_string(),
                provenance_id: provenance_identity(request),
                logical_request_id: request.request_id.clone(),
                attempt_number: 1,
                retry_reason: RetryReason::Initial,
                provider_profile_id: profile.provider_profile_id.clone(),
                model_id: model_id.to_string(),
                external_effect_id: effect_id.to_string(),
                model_request_id: request.request_id.clone(),
                provider_request_id,
                background_operation_id: None,
                usage_record_ids: Vec::new(),
                response_id: None,
                attempt_state,
                terminal_model_event_ref: None,
                reconciliation_evidence_refs: Vec::new(),
                started_at,
                completed_at: Some(now_epoch()),
            }),
            effect: Some(ExternalEffectRecord {
                effect_id: effect_id.to_string(),
                operation_type: "provider_request".to_string(),
                target_identity: format!("{}:{}", profile.provider_profile_id, model_id),
                request_fingerprint: request_fingerprint(request),
                authority_grant_id: Some(authority_grant_id),
                idempotency_key: Some(idempotency_key),
                request_state,
                response_reference: None,
                compensation_plan: None,
                compensation_state: None,
                local_transaction_id: None,
                reconciliation_state,
            }),
            failure,
        }
    }
}

/// Apply a batch of normalized events, keeping the accepted ones.
fn observe_all(
    accumulator: &mut StreamAccumulator,
    events: &mut Vec<ModelEvent>,
    incoming: Vec<ModelEvent>,
) -> Result<(), ProviderFailure> {
    for event in incoming {
        accumulator.observe(event.clone())?;
        events.push(event);
    }
    Ok(())
}

/// The typed failure and attempt/effect states an HTTP status implies.
fn http_status_failure(
    status: u16,
    retry_after_ms: Option<u64>,
    excerpt: String,
) -> (ProviderFailure, RequestState, AttemptState) {
    match status {
        401 | 403 => (
            ProviderFailure::Authentication {
                status: Some(status),
                detail: excerpt,
            },
            RequestState::Acknowledged,
            AttemptState::Failed,
        ),
        429 => (
            ProviderFailure::RateLimited {
                retry_after_ms,
                detail: excerpt,
            },
            RequestState::Acknowledged,
            AttemptState::Failed,
        ),
        408 | 503 => (
            ProviderFailure::Transport {
                detail: format!("providers returned HTTP {status}: {excerpt}"),
            },
            RequestState::Acknowledged,
            AttemptState::Failed,
        ),
        // A server error or gateway timeout does not prove the provider did no
        // work: the outcome is unknown until reconciliation (TA §36.4).
        500 | 502 | 504 => (
            ProviderFailure::TransportUnknown {
                detail: format!("providers returned HTTP {status}: {excerpt}"),
            },
            RequestState::Unknown,
            AttemptState::Unknown,
        ),
        _ => (
            ProviderFailure::InvalidResponse {
                detail: format!("providers returned HTTP {status}: {excerpt}"),
            },
            RequestState::Acknowledged,
            AttemptState::Failed,
        ),
    }
}

enum SendFailure {
    Cancelled,
    Timeout,
    Transport {
        detail: String,
        may_have_been_sent: bool,
    },
}

/// Classify a failed exchange into the typed failure and the attempt and
/// external-effect states it implies.
///
/// A cancelled, timed-out, or post-send transport failure leaves the outcome
/// unknown: the provider may have processed the request, so none of them
/// permits a blind retry (TA §36.4).
fn classify_send_failure(
    failure: SendFailure,
    timeout_ms: u64,
    secret: &Secret,
) -> (ProviderFailure, AttemptState, RequestState) {
    match failure {
        SendFailure::Cancelled => (
            ProviderFailure::Cancelled,
            AttemptState::Cancelled,
            RequestState::Sent,
        ),
        SendFailure::Timeout => (
            ProviderFailure::Timeout { timeout_ms },
            AttemptState::Unknown,
            RequestState::Sent,
        ),
        SendFailure::Transport {
            detail,
            may_have_been_sent: true,
        } => (
            ProviderFailure::TransportUnknown {
                detail: redact(&detail, &[secret.expose()]),
            },
            AttemptState::Unknown,
            RequestState::Sent,
        ),
        SendFailure::Transport {
            detail,
            may_have_been_sent: false,
        } => (
            ProviderFailure::Transport {
                detail: redact(&detail, &[secret.expose()]),
            },
            AttemptState::Failed,
            RequestState::Failed,
        ),
    }
}

/// Validates a profile for the runtime.
///
/// The integration stub server binds a loopback address, so the
/// `test-support` feature (enabled only for the test build) admits exactly
/// that one defect. Every other rule stays strict.
fn validate_runtime_profile(profile: &ProviderProfile) -> Result<(), ProfileDefect> {
    let defect = profile.validate();
    if cfg!(feature = "test-support") && defect == Err(ProfileDefect::NonPublicHost) {
        // Re-check every other rule against a public stand-in host, so
        // relaxing the host rule cannot hide a later defect.
        let mut substitute = profile.clone();
        substitute.base_url = "https://api.example.test/v1".to_string();
        return substitute.validate();
    }
    defect
}

/// Interprets a provider-declared failure inside an HTTP 200 body.
fn provider_declared_failure(body: &serde_json::Value) -> Option<ProviderFailure> {
    if let Some(error) = body.get("error").filter(|error| !error.is_null()) {
        let message = error
            .get("message")
            .and_then(|value| value.as_str())
            .or_else(|| error.as_str())
            .unwrap_or("provider declared an error");
        let kind = error
            .get("type")
            .or_else(|| error.get("code"))
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        let detail = format!("provider declared a failure ({kind}): {message}");
        return Some(match kind {
            "authentication_error" | "invalid_api_key" | "permission_error" => {
                ProviderFailure::Authentication {
                    status: None,
                    detail,
                }
            }
            "rate_limit_error" | "rate_limit_exceeded" => ProviderFailure::RateLimited {
                retry_after_ms: None,
                detail,
            },
            "invalid_request_error" => ProviderFailure::Configuration { detail },
            _ => ProviderFailure::InvalidResponse { detail },
        });
    }
    if body.get("status").and_then(|value| value.as_str()) == Some("failed") {
        let message = body
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(|value| value.as_str())
            .unwrap_or("provider reported a failed response");
        return Some(ProviderFailure::InvalidResponse {
            detail: format!("provider reported a failed response: {message}"),
        });
    }
    None
}

/// A deterministic UUID-shaped identity for a seed.
///
/// The layout is RFC 4122 version 5 with an FNV-1a content hash, so the same
/// seed always yields the same id and no extra dependency is needed.
fn deterministic_uuid(seed: &str) -> String {
    fn fnv1a(text: &[u8], mut hash: u64) -> u64 {
        for byte in text {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }
    let low = fnv1a(seed.as_bytes(), 0xcbf2_9ce4_8422_2325);
    let high = fnv1a(seed.as_bytes(), 0x8422_2325_cbf2_9ce4);
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&low.to_be_bytes());
    bytes[8..].copy_from_slice(&high.to_be_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// The identity of the TA §24.4 `ProviderRequestProvenance` record for a
/// logical request.
///
/// The provenance record is owned and persisted by the supervisor in the
/// execution ledger; the provider runtime only links an attempt to it. The
/// identity is derived deterministically from the logical request identity, so
/// every attempt of the same request resolves to the same record and the
/// provider runtime never invents prompt-, context-, or adapter-derived lineage
/// it does not hold.
pub(crate) fn provenance_identity(request: &ModelRequest) -> String {
    deterministic_uuid(&format!("{}:provenance:1", request.request_id))
}

/// The request-derived identities carried by every external-effect record.
///
/// The provider runtime does not hold the policy-issued authority grant, so it
/// derives a stable reference from the logical request identity instead of
/// leaving the SCHEMAS §2.32 fields empty. The idempotency key binds the logical
/// request to its payload fingerprint, so a changed payload can never reuse it.
/// The supervisor remains the owner of the durable write before the network
/// call and of the later reconciliation of an `UNKNOWN` outcome.
fn effect_identity(request: &ModelRequest) -> (String, String) {
    let fingerprint = request_fingerprint(request);
    (
        format!("{}:provider-authority-grant", request.request_id),
        format!("provider-request:{}:{fingerprint}", request.request_id),
    )
}

/// A stable fingerprint of the complete request material, used for
/// idempotency and as the external-effect fingerprint.
///
/// Every field of [`ModelRequest`] participates, so two requests that differ in
/// any provider-visible setting (temperature, reasoning settings, context
/// limit, service tier, privacy labels, ...) can never share an idempotency
/// key.
pub fn request_fingerprint(request: &ModelRequest) -> String {
    content_hash(&serde_json::to_string(request).unwrap_or_default())
}

/// A stable FNV-1a content hash used for request identities and fingerprints.
pub(crate) fn content_hash(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn build_usage(
    response: &nirman_domain::provider::NormalizedResponse,
    request: &ModelRequest,
    provider_request_id: Option<&str>,
) -> Vec<UsageRecord> {
    let attribution = match response.usage.source {
        nirman_domain::provider::UsageSource::Reported => AttributionStatus::Direct,
        nirman_domain::provider::UsageSource::Estimated => AttributionStatus::Estimated,
        nirman_domain::provider::UsageSource::Unavailable => AttributionStatus::Unavailable,
    };
    let mut records = Vec::new();
    for (class, amount) in [
        (RESOURCE_INPUT_TOKENS, response.usage.input_tokens),
        (RESOURCE_OUTPUT_TOKENS, response.usage.output_tokens),
    ] {
        records.push(UsageRecord {
            usage_id: format!(
                "{}-usage-{}",
                request.request_id,
                class.rsplit('.').next().unwrap_or(class)
            ),
            parent_usage_id: None,
            task_id: request.task_id.clone(),
            worker_id: request.worker_id.clone(),
            provider_request_id: provider_request_id
                .map(str::to_string)
                .or_else(|| response.provider_request_id.clone())
                .unwrap_or_else(|| request.request_id.clone()),
            process_group_id: None,
            resource_class: class.to_string(),
            reserved_amount: None,
            observed_amount: amount,
            attribution_status: attribution,
            start_event_id: None,
            end_event_id: None,
        });
    }
    records
}

#[cfg(test)]
mod tests {
    use super::{ModelRequest, deterministic_uuid, provenance_identity};

    #[test]
    fn attempt_ids_are_deterministic_uuids() {
        let id = deterministic_uuid("req-1:attempt:1");
        assert_eq!(id.len(), 36);
        assert_eq!(id, deterministic_uuid("req-1:attempt:1"));
        assert_ne!(id, deterministic_uuid("req-2:attempt:1"));
        assert_eq!(id.chars().nth(14), Some('5'), "version nibble: {id}");
        assert!(
            id.chars().all(|c| c.is_ascii_hexdigit() || c == '-'),
            "{id}"
        );
    }

    #[test]
    fn provenance_identity_is_bound_to_the_logical_request() {
        let first = ModelRequest::text("req-1", "task-1", "worker-1", "hello");
        // Same logical request, different prompt material: one provenance record.
        let same_request = ModelRequest::text("req-1", "task-1", "worker-1", "a different prompt");
        let other_request = ModelRequest::text("req-2", "task-1", "worker-1", "hello");

        let id = provenance_identity(&first);
        assert_eq!(id, provenance_identity(&same_request));
        assert_ne!(id, provenance_identity(&other_request));
        assert_ne!(
            id,
            deterministic_uuid("req-1:attempt:1"),
            "the attempt and its provenance record are distinct identities"
        );
        assert_eq!(id.len(), 36, "SCHEMAS §2.131 declares a uuid: {id}");
        assert!(!id.is_empty());
    }
}
