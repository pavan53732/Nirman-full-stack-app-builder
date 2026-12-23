//! Provider profile, request, and normalized response contracts (BS §80.5.5,
//! TA §24.2, §24.4, §24.6, §48.2).
//!
//! The profile carries only a credential *reference*. The secret itself lives in
//! the operating-system keychain and is never serialised into a profile, a task
//! record, an event payload, or a log line (AGENTS.md §12; BS §11.2).

use serde::{Deserialize, Serialize};

/// How a provider speaks, resolved from the compatibility mode per ADR-208.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompatibilityMode {
    /// `OPENAI_COMPATIBLE`.
    OpenaiCompatible,
    /// `ANTHROPIC_COMPATIBLE`.
    AnthropicCompatible,
}

impl CompatibilityMode {
    /// The wire protocols this compatibility mode permits (ADR-208).
    pub fn permitted_protocols(self) -> &'static [Protocol] {
        match self {
            Self::OpenaiCompatible => &[Protocol::ChatCompletions, Protocol::Responses],
            Self::AnthropicCompatible => &[Protocol::Messages],
        }
    }
}

/// The protocol family a profile uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    /// OpenAI chat completions.
    ChatCompletions,
    /// OpenAI responses API.
    Responses,
    /// Anthropic messages.
    Messages,
    /// A caller-declared protocol outside the three families.
    Custom,
}

/// A declared provider capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// Text generation.
    Text,
    /// Image input.
    Vision,
    /// Structured output.
    StructuredOutput,
    /// Tool calling.
    ToolCalling,
    /// Native reasoning.
    Reasoning,
}

impl Capability {
    /// The canonical token (SCHEMAS §1.62 `capabilities`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Vision => "vision",
            Self::StructuredOutput => "structured_output",
            Self::ToolCalling => "tool_calling",
            Self::Reasoning => "reasoning",
        }
    }
}

/// A user override of a discovered capability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityOverride {
    /// The capability being overridden.
    pub capability: String,
    /// Whether it is enabled.
    pub enabled: bool,
}

/// Provider status. Reachability, authentication, and capability are separate
/// states (AGENTS.md §12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderStatus {
    /// Configured but never exercised.
    Configured,
    /// Network reachable.
    Reachable,
    /// Credentials accepted.
    Authenticated,
    /// Working with a stated limitation.
    Degraded,
    /// Not usable.
    Unavailable,
}

/// The provider circuit state (TA §48.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CircuitState {
    /// Attempts flow.
    Closed,
    /// Attempts are refused until the cool-off expires.
    Open,
    /// A single probe attempt is permitted.
    HalfOpen,
}

/// A reasoning effort level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningEffort {
    /// Normal effort.
    Normal,
    /// Extended effort.
    Extended,
    /// Deep effort.
    Deep,
    /// Exhaustive effort.
    Exhaustive,
}

/// Whether a capability is present.
///
/// The canonical wire form is `true`, `false`, or the string `"unknown"`
/// (SCHEMAS §1.63), so this enum carries its own serialization instead of a
/// plain string rename.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriState {
    /// Present.
    True,
    /// Absent.
    False,
    /// Provider does not report it.
    Unknown,
}

impl Serialize for TriState {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::True => serializer.serialize_bool(true),
            Self::False => serializer.serialize_bool(false),
            Self::Unknown => serializer.serialize_str("unknown"),
        }
    }
}

impl<'de> Deserialize<'de> for TriState {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl serde::de::Visitor<'_> for Visitor {
            type Value = TriState;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a boolean or the string \"unknown\"")
            }

            fn visit_bool<E>(self, value: bool) -> Result<TriState, E> {
                Ok(if value {
                    TriState::True
                } else {
                    TriState::False
                })
            }

            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<TriState, E> {
                match value {
                    "unknown" => Ok(TriState::Unknown),
                    other => Err(E::invalid_value(serde::de::Unexpected::Str(other), &self)),
                }
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

/// How usage was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageSource {
    /// The provider reported it.
    Reported,
    /// Nirman estimated it.
    Estimated,
    /// Neither is available.
    Unavailable,
}

/// Where an attention-reliability profile's numbers came from (SCHEMAS §1.18).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AttentionProfileSource {
    /// Declared metadata, not yet measured.
    Declared,
    /// Measured by the recall probe fixture.
    Probed,
    /// Refined from mutation-broker premise mismatches.
    Learned,
    /// The probe could not complete; nothing is declared.
    #[default]
    Unprofiled,
}

/// A position bucket of the context window (SCHEMAS §2.17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PositionBucket {
    /// The beginning of the context.
    Head,
    /// Early in the context.
    Early,
    /// The middle.
    Middle,
    /// Late in the context.
    Late,
    /// The end of the context.
    Tail,
}

/// How sensitive recall is to distractors (SCHEMAS §1.18).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DistractorSensitivity {
    /// Low sensitivity.
    Low,
    /// Medium sensitivity.
    Medium,
    /// High sensitivity.
    High,
    /// Not measured.
    #[default]
    Unknown,
}

/// Confidence in an attention-reliability profile (SCHEMAS §1.18).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AttentionConfidence {
    /// High confidence.
    High,
    /// Medium confidence.
    Medium,
    /// Low confidence.
    #[default]
    Low,
}

/// One positional recall measurement (SCHEMAS §2.17 `PositionalRecallCell`).
///
/// The Rust type name is local to this module so it does not shadow the
/// canonical schema name; its wire fields are exactly §2.17.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecallCell {
    /// How full the context was, as a fraction.
    pub fill_bucket: f32,
    /// Where in the context the needle sat.
    pub position_bucket: PositionBucket,
    /// Literal recall pass rate.
    pub literal_pass_rate: f32,
    /// Gist recall pass rate.
    pub gist_pass_rate: f32,
    /// Probe samples behind the rates.
    pub samples: usize,
}

/// Multi-needle recall summary (SCHEMAS §1.18).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiNeedleRecall {
    /// Needles placed per probe.
    pub needle_count: usize,
    /// Pass rate across probes.
    pub pass_rate: f32,
}

/// Declared physical context capacity and attention metadata (SCHEMAS §1.18,
/// BS §53.11, TA §19.2). This is capability metadata, never an execution
/// budget: it may change placement and provider selection and never pauses,
/// throttles, degrades, or fails valid work (ADR-219, ADR-218).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttentionReliabilityProfile {
    /// Profile identity.
    pub profile_id: String,
    /// The provider profile it describes.
    pub provider_profile_id: String,
    /// The model it describes.
    pub model_id: String,
    /// Provenance of the measurements.
    pub source: AttentionProfileSource,
    /// The model's declared physical context window in tokens.
    pub declared_context_tokens: usize,
    /// Measured reliable literal recall span, in tokens.
    pub reliable_literal_span_tokens: Option<usize>,
    /// Measured reliable gist recall span, in tokens.
    pub reliable_gist_span_tokens: Option<usize>,
    /// Per-position recall measurements.
    pub positional_recall: Vec<RecallCell>,
    /// Multi-needle recall summary.
    pub multi_needle_recall: Option<MultiNeedleRecall>,
    /// Distractor sensitivity.
    pub distractor_sensitivity: DistractorSensitivity,
    /// Constraint retention after compaction.
    pub post_compaction_retention: Option<f32>,
    /// Recall decay over tool results.
    pub tool_result_recall_decay: Option<f32>,
    /// Whether the provider supports prefix caching.
    pub supports_prefix_caching: bool,
    /// Whether the provider supports structured caching.
    pub supports_structured_cache: bool,
    /// When the profile was last probed, RFC 3339.
    pub last_probed_at: Option<String>,
    /// The probe fixture that produced it.
    pub probe_fixture_id: Option<String>,
    /// Evidence backing the profile.
    pub evidence_ids: Vec<String>,
    /// Confidence in the profile.
    pub confidence: AttentionConfidence,
}

/// Provider-reported reasoning capability (SCHEMAS §1.63).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReasoningCapabilityProfile {
    /// Native reasoning support.
    pub supports_native_reasoning: TriState,
    /// Effort levels the provider accepts.
    pub supported_effort_levels: Vec<ReasoningEffort>,
    /// Provider metadata ceiling on reasoning tokens. Telemetry only; never a
    /// Nirman execution budget (BS §72).
    pub max_reasoning_tokens: Option<u32>,
    /// How reasoning usage is obtained.
    pub reasoning_usage: UsageSource,
    /// Per-effort provider parameter mapping.
    pub effort_parameter_mapping: Vec<EffortParameterMapping>,
    /// Whether the provider accepts a different effort on each request.
    pub supports_per_request_effort_change: bool,
    /// Whether reasoning continues across provider requests.
    pub supports_continuation: TriState,
}

impl Default for ReasoningCapabilityProfile {
    fn default() -> Self {
        Self {
            supports_native_reasoning: TriState::Unknown,
            supported_effort_levels: Vec::new(),
            max_reasoning_tokens: None,
            reasoning_usage: UsageSource::Unavailable,
            effort_parameter_mapping: Vec::new(),
            supports_per_request_effort_change: false,
            supports_continuation: TriState::Unknown,
        }
    }
}

/// One effort level's provider parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffortParameterMapping {
    /// The Nirman effort level.
    pub effort_level: ReasoningEffort,
    /// The provider parameters it maps to.
    pub provider_parameters: serde_json::Value,
}

/// How a failed provider request may be retried (SCHEMAS §1.65).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryPolicy {
    /// Maximum retries.
    pub max_retries: u32,
    /// Backoff before the first retry, in seconds.
    pub initial_backoff_seconds: f32,
    /// Backoff ceiling, in seconds.
    pub max_backoff_seconds: f32,
    /// Backoff growth factor.
    pub backoff_multiplier: f32,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 3,
            initial_backoff_seconds: 1.0,
            max_backoff_seconds: 60.0,
            backoff_multiplier: 2.0,
        }
    }
}

/// Per-profile request settings (SCHEMAS §1.64).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestSettings {
    /// Sampling temperature, 0.0-2.0.
    pub temperature: f32,
    /// Optional output-token ceiling sent to the provider.
    pub max_tokens: Option<u32>,
    /// Deterministic request timeout in seconds.
    pub timeout_seconds: u64,
    /// Optional retry policy.
    pub retry_policy: Option<RetryPolicy>,
}

impl Default for RequestSettings {
    fn default() -> Self {
        Self {
            temperature: 0.7,
            max_tokens: None,
            timeout_seconds: 120,
            retry_policy: None,
        }
    }
}

/// A configured AI provider (SCHEMAS §1.62).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderProfile {
    /// Profile identity.
    pub provider_profile_id: String,
    /// Display name.
    pub display_name: String,
    /// Compatibility mode.
    pub compatibility_mode: CompatibilityMode,
    /// Protocol family.
    pub protocol: Protocol,
    /// Base URL.
    pub base_url: String,
    /// Keychain reference for the API key, never the key.
    pub api_key_secret_ref: String,
    /// Keychain references for sensitive custom headers.
    pub custom_headers_secret_refs: Vec<String>,
    /// Model identity.
    pub model_id: String,
    /// Optional vision model identity.
    pub vision_model_id: Option<String>,
    /// Optional reasoning model identity.
    pub reasoning_model_id: Option<String>,
    /// Optional organization identity.
    pub organization_id: Option<String>,
    /// Optional project identity.
    pub project_id: Option<String>,
    /// Declared capabilities.
    pub capabilities: Vec<Capability>,
    /// User overrides of discovered capabilities.
    pub capability_overrides: Vec<CapabilityOverride>,
    /// Attention reliability metadata.
    pub attention_capabilities: AttentionReliabilityProfile,
    /// Reasoning capability metadata.
    pub reasoning_capability_profile: ReasoningCapabilityProfile,
    /// Default reasoning effort.
    pub default_reasoning_effort: ReasoningEffort,
    /// Request settings.
    pub request_settings: RequestSettings,
    /// Optional privacy policy reference.
    pub privacy_policy: Option<String>,
    /// Optional network policy reference.
    pub network_policy: Option<String>,
    /// Whether the profile is enabled.
    pub enabled: bool,
    /// Current status.
    pub status: ProviderStatus,
    /// Last connection test, RFC 3339.
    pub last_connection_test: Option<String>,
    /// Creation time, RFC 3339.
    pub created_at: String,
    /// Last update time, RFC 3339.
    pub updated_at: String,
    /// Provider circuit state.
    pub provider_circuit_state: CircuitState,
}

/// A profile validation defect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileDefect {
    /// The base URL is not an absolute http(s) URL.
    InvalidBaseUrl,
    /// The base URL names localhost, a loopback address, or a private range.
    /// Only a network-reachable cloud endpoint is accepted (BS §8.1, ADR-262).
    NonPublicHost,
    /// The base URL is plaintext HTTP to a non-loopback host.
    PlaintextTransport,
    /// The credential reference is empty.
    MissingCredentialReference,
    /// The profile carries something shaped like a raw credential instead of a
    /// reference: a key in a credential reference, a header value, or userinfo
    /// in the base URL.
    RawCredentialInProfile,
    /// The model identity is empty.
    MissingModel,
    /// The protocol is not permitted by the compatibility mode (ADR-208).
    ProtocolNotPermittedByCompatibilityMode,
    /// Vision is declared without a vision model.
    VisionWithoutModel,
    /// The request timeout is zero.
    ZeroTimeout,
}

impl ProfileDefect {
    /// A stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidBaseUrl => "PROFILE_INVALID_BASE_URL",
            Self::NonPublicHost => "PROFILE_NON_PUBLIC_HOST",
            Self::PlaintextTransport => "PROFILE_PLAINTEXT_TRANSPORT",
            Self::MissingCredentialReference => "PROFILE_MISSING_CREDENTIAL_REFERENCE",
            Self::RawCredentialInProfile => "PROFILE_RAW_CREDENTIAL",
            Self::MissingModel => "PROFILE_MISSING_MODEL",
            Self::ProtocolNotPermittedByCompatibilityMode => "PROFILE_PROTOCOL_NOT_PERMITTED",
            Self::VisionWithoutModel => "PROFILE_VISION_WITHOUT_MODEL",
            Self::ZeroTimeout => "PROFILE_ZERO_TIMEOUT",
        }
    }
}

impl std::fmt::Display for ProfileDefect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

/// The host of an absolute http(s) URL, without userinfo, port, or IPv6
/// brackets.
fn url_host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or_default();
    if let Some(bracketed) = authority.strip_prefix('[') {
        return bracketed.split(']').next();
    }
    Some(authority.split(':').next().unwrap_or_default())
}

/// Returns true when `host` is localhost, a loopback address, an unspecified
/// address, a link-local address, or an RFC-1918 private address.
///
/// Only a network-reachable cloud endpoint is a valid provider base URL
/// (BS §8.1; ADR-262).
fn is_local_or_private_host(host: &str) -> bool {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    if host == "::1" || host == "::" {
        return true;
    }
    if let Some(mapped) = host.strip_prefix("::ffff:") {
        return is_local_or_private_host(mapped);
    }
    if host.contains(':') {
        // IPv6 unique-local (fc00::/7) and link-local (fe80::/10).
        let first = host.split(':').next().unwrap_or_default();
        if first.len() >= 2 {
            let byte = u8::from_str_radix(&first[..2.min(first.len())], 16).unwrap_or(0);
            return (byte & 0xfe) == 0xfc || (byte == 0xfe && first.len() >= 3);
        }
        return false;
    }
    let octets: Vec<&str> = host.split('.').collect();
    if octets.len() == 4
        && let (Ok(a), Ok(b)) = (octets[0].parse::<u8>(), octets[1].parse::<u8>())
    {
        return a == 0
            || a == 127
            || a == 10
            || (a == 172 && (16..=31).contains(&b))
            || (a == 192 && b == 168)
            || (a == 169 && b == 254);
    }
    false
}

/// Returns true when `base_url` is an absolute http(s) URL with a host.
fn is_absolute_http_url(url: &str) -> bool {
    url_host(url).is_some_and(|host| !host.is_empty())
}

/// Returns true when the URL authority carries `user[:password]@` userinfo.
///
/// A credential in a base URL would be stored verbatim in the durable provider
/// profile, which BS §8.4 and AGENTS.md §12 forbid; credentials live in the
/// keychain and the profile carries only references.
fn url_has_userinfo(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    authority.contains('@')
}

/// A capability name reduced to its comparable form: lower-case with the
/// `_`/`-` separators removed, so `structured_output` and `structuredOutput`
/// compare equal.
fn normalize_capability_name(name: &str) -> String {
    name.chars()
        .filter(|c| *c != '_' && *c != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

/// Returns true when the reference is shaped like a raw API key rather than a
/// keychain reference.
fn looks_like_raw_credential(reference: &str) -> bool {
    let lowered = reference.to_ascii_lowercase();
    lowered.starts_with("sk-")
        || lowered.starts_with("bearer ")
        || (reference.len() > 40
            && reference
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
}

impl ProviderProfile {
    /// Validate the profile against the profile contract. A defect names the
    /// violated rule, so the profile is rejected rather than repaired.
    pub fn validate(&self) -> Result<(), ProfileDefect> {
        if !is_absolute_http_url(&self.base_url) {
            return Err(ProfileDefect::InvalidBaseUrl);
        }
        if url_has_userinfo(&self.base_url) {
            return Err(ProfileDefect::RawCredentialInProfile);
        }
        if url_host(&self.base_url).is_some_and(is_local_or_private_host) {
            return Err(ProfileDefect::NonPublicHost);
        }
        if self.base_url.starts_with("http://") {
            return Err(ProfileDefect::PlaintextTransport);
        }
        if self.api_key_secret_ref.trim().is_empty() {
            return Err(ProfileDefect::MissingCredentialReference);
        }
        if looks_like_raw_credential(&self.api_key_secret_ref) {
            return Err(ProfileDefect::RawCredentialInProfile);
        }
        for reference in &self.custom_headers_secret_refs {
            if reference.trim().is_empty() {
                continue;
            }
            if looks_like_raw_credential(reference) {
                return Err(ProfileDefect::RawCredentialInProfile);
            }
        }
        if self.model_id.trim().is_empty() {
            return Err(ProfileDefect::MissingModel);
        }
        if self.protocol != Protocol::Custom
            && !self
                .compatibility_mode
                .permitted_protocols()
                .contains(&self.protocol)
        {
            return Err(ProfileDefect::ProtocolNotPermittedByCompatibilityMode);
        }
        if self.capabilities.contains(&Capability::Vision) && self.vision_model_id.is_none() {
            return Err(ProfileDefect::VisionWithoutModel);
        }
        if self.request_settings.timeout_seconds == 0 {
            return Err(ProfileDefect::ZeroTimeout);
        }
        Ok(())
    }

    /// The model identity used for a request that needs `capability`.
    pub fn model_for(&self, capability: Capability) -> &str {
        match capability {
            Capability::Vision => self.vision_model_id.as_deref().unwrap_or(&self.model_id),
            Capability::Reasoning => self.reasoning_model_id.as_deref().unwrap_or(&self.model_id),
            _ => &self.model_id,
        }
    }

    /// True when the profile declares `capability`, after applying overrides.
    ///
    /// An override names a capability with its canonical token
    /// (`structured_output`), the same token the `capabilities` list uses. The
    /// comparison ignores case and the `_`/`-` separators so a client may send
    /// `structuredOutput` without silently failing to override.
    pub fn supports(&self, capability: Capability) -> bool {
        let name = normalize_capability_name(capability.as_str());
        let declared = self.capabilities.contains(&capability);
        for over in &self.capability_overrides {
            if normalize_capability_name(&over.capability) == name {
                return over.enabled;
            }
        }
        declared
    }
}

/// One block of a normalized provider response (TA §48.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResponseBlock {
    /// A text block.
    Text {
        /// The text.
        text: String,
    },
    /// A tool call.
    ToolCall {
        /// Provider-issued call identity.
        call_id: String,
        /// Tool name.
        name: String,
        /// Raw JSON arguments.
        arguments: serde_json::Value,
    },
    /// A tool result supplied in a continuation.
    ToolResult {
        /// The call being answered.
        call_id: String,
        /// The result payload.
        content: serde_json::Value,
    },
    /// Structured output validated against the request schema.
    StructuredOutput {
        /// The parsed object.
        value: serde_json::Value,
    },
    /// An image block (TA §48.2). A provider may return generated or
    /// referenced media alongside text.
    Image {
        /// MIME type, for example `image/png`.
        media_type: String,
        /// Base64-encoded image bytes, when the image is inline.
        data_base64: Option<String>,
        /// Remote image URL, when the image is referenced rather than inline.
        url: Option<String>,
    },
}

/// Token usage for one request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    /// Input tokens, when known.
    pub input_tokens: Option<u64>,
    /// Output tokens, when known.
    pub output_tokens: Option<u64>,
    /// Total tokens, when known.
    pub total_tokens: Option<u64>,
    /// Where the numbers came from.
    pub source: UsageSource,
}

impl TokenUsage {
    /// Usage that the provider did not report and that Nirman did not estimate.
    pub fn unavailable() -> Self {
        Self {
            input_tokens: None,
            output_tokens: None,
            total_tokens: None,
            source: UsageSource::Unavailable,
        }
    }

    /// A provider-reported usage triple.
    pub fn reported(input: u64, output: u64) -> Self {
        Self {
            input_tokens: Some(input),
            output_tokens: Some(output),
            total_tokens: Some(input + output),
            source: UsageSource::Reported,
        }
    }

    /// Nil when the provider reported nothing at all.
    pub fn is_empty(&self) -> bool {
        self.input_tokens.is_none() && self.output_tokens.is_none() && self.total_tokens.is_none()
    }
}

/// Why generation stopped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishReason {
    /// Natural stop.
    Stop,
    /// Output ceiling reached.
    Length,
    /// The model wants a tool executed.
    ToolCalls,
    /// Content policy.
    ContentFilter,
    /// An unrecognised provider value, preserved verbatim.
    Other(String),
}

/// The reasoning effort a request asked for, the effort the provider was
/// actually asked to use, and any constraint that separates the two
/// (BS §8.2; TA §24.4).
///
/// The runtime never claims to have represented an effort the provider cannot
/// express: when the requested level is unsupported it downgrades according to
/// policy and records the constraint here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReasoningEffortOutcome {
    /// The effort the caller requested.
    pub requested_effort: ReasoningEffort,
    /// The effort actually granted and mapped to provider parameters.
    pub granted_effort: ReasoningEffort,
    /// Why `granted_effort` differs from `requested_effort`, or why no
    /// provider parameters could be applied.
    pub constraint: Option<String>,
    /// The provider-specific parameters applied for the granted effort.
    pub provider_parameters: serde_json::Value,
}

/// One normalized provider response, independent of protocol family.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedResponse {
    /// Nirman request identity.
    pub request_id: String,
    /// Provider-issued response identity, when present.
    pub provider_request_id: Option<String>,
    /// The profile that served it.
    pub provider_profile_id: String,
    /// The model that served it.
    pub model_id: String,
    /// Normalized content.
    pub blocks: Vec<ResponseBlock>,
    /// Normalized usage.
    pub usage: TokenUsage,
    /// Finish reason.
    pub finish_reason: FinishReason,
    /// Whether the request may be retried as-is.
    pub retryable: bool,
    /// Wall-clock latency in milliseconds.
    pub latency_ms: u64,
    /// The reasoning effort requested, granted, and any constraint, when the
    /// request carried reasoning settings.
    pub reasoning_effort: Option<ReasoningEffortOutcome>,
}

impl NormalizedResponse {
    /// Concatenated text blocks.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for block in &self.blocks {
            if let ResponseBlock::Text { text } = block {
                out.push_str(text);
            }
        }
        out
    }
}

/// The basic provider failure classes of BS §26 / TA §48.3.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "class", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProviderFailure {
    /// The provider rejected the credentials. Never retried blindly.
    Authentication {
        /// HTTP status, when one was observed.
        status: Option<u16>,
        /// Redacted detail.
        detail: String,
    },
    /// The provider refused because of rate limiting.
    RateLimited {
        /// Provider-requested wait, when stated.
        retry_after_ms: Option<u64>,
        /// Redacted detail.
        detail: String,
    },
    /// The request did not complete inside the deterministic timeout.
    Timeout {
        /// The timeout that fired, milliseconds.
        timeout_ms: u64,
    },
    /// The caller cancelled the request.
    Cancelled,
    /// The transport failed before the request was sent.
    Transport {
        /// Redacted detail.
        detail: String,
    },
    /// The transport failed after the request may have been sent. The external
    /// effect is `UNKNOWN` and is never retried until it is reconciled.
    TransportUnknown {
        /// Redacted detail.
        detail: String,
    },
    /// The provider response could not be trusted or parsed.
    InvalidResponse {
        /// Redacted detail naming the violated expectation.
        detail: String,
    },
    /// The request was rejected before it was sent.
    Configuration {
        /// The violated rule.
        detail: String,
    },
}

impl ProviderFailure {
    /// A stable machine-readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Authentication { .. } => "PROVIDER_AUTHENTICATION_FAILED",
            Self::RateLimited { .. } => "PROVIDER_RATE_LIMITED",
            Self::Timeout { .. } => "PROVIDER_TIMEOUT",
            Self::Cancelled => "PROVIDER_CANCELLED",
            Self::Transport { .. } => "PROVIDER_TRANSPORT_FAILED",
            Self::TransportUnknown { .. } => "PROVIDER_TRANSPORT_UNKNOWN",
            Self::InvalidResponse { .. } => "PROVIDER_INVALID_RESPONSE",
            Self::Configuration { .. } => "PROVIDER_CONFIGURATION",
        }
    }

    /// Whether an unchanged retry is permitted (TA §48.3, §36.4).
    ///
    /// A timeout, a cancelled request, and a post-send transport failure are
    /// `UNKNOWN` external effects: the provider may have processed the request,
    /// so none is retried until reconciliation resolves it (TA §36.4).
    /// Authentication, configuration, and invalid-response failures are never
    /// blind retries either.
    pub fn is_retryable(&self) -> bool {
        matches!(self, Self::Transport { .. } | Self::RateLimited { .. })
    }

    /// Redacted human-readable detail.
    pub fn detail(&self) -> String {
        match self {
            Self::Authentication { detail, .. }
            | Self::RateLimited { detail, .. }
            | Self::Transport { detail }
            | Self::TransportUnknown { detail }
            | Self::InvalidResponse { detail }
            | Self::Configuration { detail } => detail.clone(),
            Self::Timeout { timeout_ms } => {
                format!("request exceeded its {timeout_ms} ms timeout")
            }
            Self::Cancelled => "request was cancelled by the caller".to_string(),
        }
    }
}

impl std::fmt::Display for ProviderFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code(), self.detail())
    }
}

/// Attribution status of a resource measurement (SCHEMAS §2.33).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AttributionStatus {
    /// Measured on the entity itself.
    Direct,
    /// Inherited from an ancestor.
    Inherited,
    /// Shared across consumers.
    Shared,
    /// Estimated, not observed.
    Estimated,
    /// Unavailable.
    Unavailable,
}

impl AttributionStatus {
    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "DIRECT",
            Self::Inherited => "INHERITED",
            Self::Shared => "SHARED",
            Self::Estimated => "ESTIMATED",
            Self::Unavailable => "UNAVAILABLE",
        }
    }
}

/// A durable resource-usage record (SCHEMAS §2.33, TA §36.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageRecord {
    /// Record identity.
    pub usage_id: String,
    /// Parent usage, when this record is a child.
    pub parent_usage_id: Option<String>,
    /// Owning task.
    pub task_id: String,
    /// Owning worker.
    pub worker_id: String,
    /// The provider request this usage belongs to.
    pub provider_request_id: String,
    /// Process group, for process resource classes.
    pub process_group_id: Option<String>,
    /// The resource class measured.
    pub resource_class: String,
    /// Reserved amount, when a reservation exists.
    pub reserved_amount: Option<u64>,
    /// Observed amount.
    pub observed_amount: Option<u64>,
    /// How the amount was attributed.
    pub attribution_status: AttributionStatus,
    /// Event that opened the measurement.
    pub start_event_id: Option<String>,
    /// Event that closed the measurement.
    pub end_event_id: Option<String>,
}

/// The resource classes a provider request records.
pub const RESOURCE_INPUT_TOKENS: &str = "model.input_tokens";
/// Output tokens.
pub const RESOURCE_OUTPUT_TOKENS: &str = "model.output_tokens";

/// Per-request reasoning settings (SCHEMAS §2.21, TA §24.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReasoningSettings {
    /// The effort level for this request.
    pub effort_level: ReasoningEffort,
    /// Provider metadata ceiling on reasoning tokens. Never an execution budget.
    pub max_reasoning_tokens_optional: Option<u32>,
    /// Provider metadata ceiling on reasoning time. Never an execution budget.
    pub max_reasoning_time_ms_optional: Option<u64>,
    /// Provider-native reasoning parameters.
    pub provider_native_parameters: Option<serde_json::Value>,
    /// The deliberation this request belongs to.
    pub deliberation_id: Option<String>,
    /// The pass number within the deliberation.
    pub pass_number: Option<u32>,
    /// The effort grant backing the request.
    pub effort_grant_id: Option<String>,
}

/// The class of prompt that produced a provider request (SCHEMAS §2.130).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PromptClass {
    /// The coordinator's own prompt.
    Coordinator,
    /// A worker's prompt.
    Worker,
    /// A skill instruction package.
    Skill,
    /// A deliberation pass.
    Deliberation,
    /// A review prompt.
    Review,
}

/// The local retention class of a provenance record (SCHEMAS §2.130).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LocalRetentionClass {
    /// Retained for the session.
    Session,
    /// Retained for the project.
    Project,
    /// Retained until the user unpins it.
    UserPinned,
}

/// The deletion state of a provenance record (SCHEMAS §2.130).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeletionStatus {
    /// Live.
    Active,
    /// Deletion requested but dependency-gated.
    DeletionRequested,
    /// Deleted, leaving a tombstone.
    Deleted,
}

/// Why a provenance record cannot yet be deleted (SCHEMAS §2.130).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RetentionDependencyKind {
    /// An active task needs it.
    ActiveTask,
    /// A retry is pending.
    PendingRetry,
    /// An external effect is unresolved.
    UnresolvedExternalEffect,
    /// A recovery is in progress.
    Recovery,
    /// Evidence references it.
    Evidence,
    /// Usage attribution references it.
    UsageAttribution,
    /// An audit hold applies.
    AuditHold,
}

/// One retention dependency of a provenance record (SCHEMAS §2.130).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetentionDependencyRef {
    /// The kind of dependency.
    pub dependency_kind: RetentionDependencyKind,
    /// The identity of the dependent record.
    pub dependency_id: String,
}

/// Durable, non-sensitive provider-request lineage (SCHEMAS §2.130,
/// TA §24.4, ADR-254).
///
/// One record per logical request, spanning one or more
/// `ProviderRequestAttempt` records. It stores identities, hashes, revisions,
/// and references only: never a credential, sensitive header, excluded
/// content, raw private reasoning, or an unapproved raw prompt archive. The
/// supervisor owns its persistence in the execution ledger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderRequestProvenance {
    /// Provenance identity.
    pub provenance_id: String,
    /// The logical request this lineage belongs to.
    pub logical_request_id: String,
    /// Owning task.
    pub task_id: String,
    /// Owning worker.
    pub worker_id: String,
    /// Owning session.
    pub session_id: String,
    /// Owning conversation, when one exists.
    pub conversation_id: Option<String>,
    /// Correlation identity of the originating command.
    pub correlation_id: String,
    /// Causation identity of the originating event.
    pub causation_id: String,
    /// The prompt class.
    pub prompt_class: PromptClass,
    /// The governing prompt contract.
    pub prompt_contract_id: String,
    /// The governing prompt contract version.
    pub prompt_contract_version: String,
    /// The runtime instruction artifact, when one exists.
    pub runtime_instruction_artifact_id: Option<String>,
    /// The runtime instruction artifact hash, when one exists.
    pub runtime_instruction_artifact_hash: Option<String>,
    /// The canonical template, when a real one exists.
    pub template_id: Option<String>,
    /// The canonical template version, when a real one exists.
    pub template_version: Option<String>,
    /// The canonical template hash, when a real one exists.
    pub template_hash: Option<String>,
    /// The context package identity.
    pub context_id: String,
    /// The context package integrity hash.
    pub context_integrity_hash: String,
    /// The goal revision the request was built under.
    pub goal_revision: Option<String>,
    /// The plan revision the request was built under.
    pub plan_revision: Option<String>,
    /// The project revision the request was built under.
    pub project_revision: Option<String>,
    /// The evidence revision the request was built under.
    pub evidence_revision: Option<String>,
    /// The provider profile that served it.
    pub provider_profile_id: String,
    /// The model identity.
    pub model_id: String,
    /// The adapter identity.
    pub provider_adapter_id: String,
    /// The adapter version.
    pub provider_adapter_version: String,
    /// Hash of the canonical provider-independent request.
    pub provider_neutral_request_hash: String,
    /// Fingerprint that identifies the same logical intended request across
    /// attempts.
    pub retry_equivalence_fingerprint: String,
    /// Hash of the effective request settings.
    pub request_settings_hash: String,
    /// Hash of the tool schema, when tools were offered.
    pub tool_schema_hash: Option<String>,
    /// Hash of the structured-output schema, when one was required.
    pub structured_output_schema_hash: Option<String>,
    /// Privacy classification of the request.
    pub privacy_classification: String,
    /// The provider-context envelope that governed transmission.
    pub provider_context_envelope_ref: String,
    /// Local retention class.
    pub local_retention_class: LocalRetentionClass,
    /// Deletion state.
    pub deletion_status: DeletionStatus,
    /// Records that block deletion.
    pub retention_dependency_refs: Vec<RetentionDependencyRef>,
    /// Records whose change invalidates this provenance.
    pub invalidation_dependency_refs: Vec<String>,
    /// The attempts under this logical request.
    pub attempt_ids: Vec<String>,
    /// Normalized response events produced.
    pub normalized_response_event_refs: Vec<String>,
    /// Proposals produced from the responses.
    pub proposal_refs: Vec<String>,
    /// Validation evidence produced.
    pub validation_evidence_refs: Vec<String>,
    /// The schema version of the record.
    pub schema_version: String,
    /// Creation time, RFC 3339.
    pub created_at: String,
    /// Last update time, RFC 3339.
    pub updated_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> ProviderProfile {
        ProviderProfile {
            provider_profile_id: "p1".into(),
            display_name: "Test".into(),
            compatibility_mode: CompatibilityMode::OpenaiCompatible,
            protocol: Protocol::ChatCompletions,
            base_url: "https://api.example.test/v1".into(),
            api_key_secret_ref: "keyring:nirman:provider:p1".into(),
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
            request_settings: RequestSettings::default(),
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

    #[test]
    fn a_valid_profile_is_accepted() {
        assert_eq!(profile().validate(), Ok(()));
    }

    #[test]
    fn a_raw_key_in_the_reference_is_rejected() {
        let mut p = profile();
        p.api_key_secret_ref = "sk-live-abcdef".into();
        assert_eq!(p.validate(), Err(ProfileDefect::RawCredentialInProfile));
        assert_eq!(
            ProfileDefect::RawCredentialInProfile.code(),
            "PROFILE_RAW_CREDENTIAL"
        );
    }

    #[test]
    fn a_protocol_outside_the_compatibility_mode_is_rejected() {
        let mut p = profile();
        p.protocol = Protocol::Messages;
        assert_eq!(
            p.validate(),
            Err(ProfileDefect::ProtocolNotPermittedByCompatibilityMode)
        );
    }

    #[test]
    fn plaintext_http_to_a_public_host_is_rejected() {
        let mut p = profile();
        p.base_url = "http://api.example.test/v1".into();
        assert_eq!(p.validate(), Err(ProfileDefect::PlaintextTransport));
    }

    #[test]
    fn local_and_private_hosts_are_rejected_for_both_schemes() {
        for url in [
            "http://127.0.0.1:8080/v1",
            "https://127.0.0.1/v1",
            "https://localhost/v1",
            "https://api.localhost/v1",
            "https://192.168.1.10/v1",
            "https://10.1.2.3/v1",
            "https://172.20.0.5/v1",
            "https://169.254.1.1/v1",
            "https://[::1]/v1",
            "https://[::]/v1",
            "https://[fd00::1]/v1",
            "https://[fe80::1]/v1",
        ] {
            let mut p = profile();
            p.base_url = url.into();
            assert_eq!(p.validate(), Err(ProfileDefect::NonPublicHost), "{url}");
        }
    }

    #[test]
    fn a_public_host_is_accepted_over_https() {
        for url in [
            "https://api.example.test/v1",
            "https://172.32.0.1/v1",
            "https://11.0.0.1/v1",
        ] {
            let mut p = profile();
            p.base_url = url.into();
            assert_eq!(p.validate(), Ok(()), "{url}");
        }
    }

    #[test]
    fn a_zero_timeout_is_rejected() {
        let mut p = profile();
        p.request_settings.timeout_seconds = 0;
        assert_eq!(p.validate(), Err(ProfileDefect::ZeroTimeout));
    }

    #[test]
    fn request_settings_defaults_follow_the_schema() {
        let settings = RequestSettings::default();
        assert_eq!(settings.temperature, 0.7);
        assert_eq!(settings.timeout_seconds, 120);
        assert!(settings.retry_policy.is_none());
        let value = serde_json::to_value(&settings).expect("serialize");
        assert!(value.get("timeoutSeconds").is_some());
        assert!(value.get("maxTokens").is_some());
        assert!(value.get("retryPolicy").is_some());
        assert!(value.get("timeoutMs").is_none());
        let policy = RetryPolicy::default();
        assert_eq!(policy.max_retries, 3);
        assert_eq!(policy.initial_backoff_seconds, 1.0);
        assert_eq!(policy.max_backoff_seconds, 60.0);
        assert_eq!(policy.backoff_multiplier, 2.0);
    }

    #[test]
    fn reasoning_capability_profile_carries_the_schema_fields() {
        let reasoning = ReasoningCapabilityProfile::default();
        assert!(!reasoning.supports_per_request_effort_change);
        assert_eq!(reasoning.supports_continuation, TriState::Unknown);
        let value = serde_json::to_value(&reasoning).expect("serialize");
        assert_eq!(value["supportsPerRequestEffortChange"], false);
        assert_eq!(value["supportsContinuation"], "unknown");
    }

    #[test]
    fn capability_overrides_beat_declarations() {
        let mut p = profile();
        p.capabilities.push(Capability::Vision);
        p.vision_model_id = Some("vision-model".into());
        assert!(p.supports(Capability::Vision));
        p.capability_overrides.push(CapabilityOverride {
            capability: "vision".into(),
            enabled: false,
        });
        assert!(!p.supports(Capability::Vision));
        assert_eq!(p.model_for(Capability::Vision), "vision-model");
    }

    #[test]
    fn an_image_block_is_a_normalized_response_block() {
        let block = ResponseBlock::Image {
            media_type: "image/png".into(),
            data_base64: Some("iVBORw0KGgo=".into()),
            url: None,
        };
        let value = serde_json::to_value(&block).expect("serialize");
        assert_eq!(value["kind"], "image");
        assert_eq!(value["media_type"], "image/png");
        let restored: ResponseBlock = serde_json::from_value(value).expect("deserialize");
        assert_eq!(restored, block);
    }

    #[test]
    fn the_reasoning_effort_outcome_records_requested_granted_and_constraint() {
        let outcome = ReasoningEffortOutcome {
            requested_effort: ReasoningEffort::Exhaustive,
            granted_effort: ReasoningEffort::Extended,
            constraint: Some("requested effort is unsupported".into()),
            provider_parameters: serde_json::json!({ "reasoning": { "effort": "high" } }),
        };
        let value = serde_json::to_value(&outcome).expect("serialize");
        assert_eq!(value["requestedEffort"], "exhaustive");
        assert_eq!(value["grantedEffort"], "extended");
        assert_eq!(value["constraint"], "requested effort is unsupported");
        assert_eq!(value["providerParameters"]["reasoning"]["effort"], "high");
    }

    #[test]
    fn provider_request_provenance_round_trips_the_canonical_fields() {
        let provenance = ProviderRequestProvenance {
            provenance_id: "prov-1".into(),
            logical_request_id: "req-1".into(),
            task_id: "task-1".into(),
            worker_id: "worker-1".into(),
            session_id: "session-1".into(),
            conversation_id: None,
            correlation_id: "corr-1".into(),
            causation_id: "cause-1".into(),
            prompt_class: PromptClass::Worker,
            prompt_contract_id: "prompt.worker".into(),
            prompt_contract_version: "1".into(),
            runtime_instruction_artifact_id: None,
            runtime_instruction_artifact_hash: None,
            template_id: None,
            template_version: None,
            template_hash: None,
            context_id: "ctx-1".into(),
            context_integrity_hash: "sha256:ctx".into(),
            goal_revision: None,
            plan_revision: Some("plan-3".into()),
            project_revision: Some("proj-7".into()),
            evidence_revision: None,
            provider_profile_id: "profile-1".into(),
            model_id: "model-1".into(),
            provider_adapter_id: "chat-completions".into(),
            provider_adapter_version: "1".into(),
            provider_neutral_request_hash: "sha256:req".into(),
            retry_equivalence_fingerprint: "fp-1".into(),
            request_settings_hash: "sha256:settings".into(),
            tool_schema_hash: None,
            structured_output_schema_hash: None,
            privacy_classification: "project".into(),
            provider_context_envelope_ref: "envelope-1".into(),
            local_retention_class: LocalRetentionClass::Project,
            deletion_status: DeletionStatus::Active,
            retention_dependency_refs: vec![RetentionDependencyRef {
                dependency_kind: RetentionDependencyKind::UnresolvedExternalEffect,
                dependency_id: "effect-1".into(),
            }],
            invalidation_dependency_refs: vec!["profile-1".into()],
            attempt_ids: vec!["attempt-1".into()],
            normalized_response_event_refs: vec!["event-1".into()],
            proposal_refs: Vec::new(),
            validation_evidence_refs: Vec::new(),
            schema_version: "1".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:01Z".into(),
        };
        let value = serde_json::to_value(&provenance).expect("serialize");
        assert_eq!(value["promptClass"], "WORKER");
        assert_eq!(value["localRetentionClass"], "PROJECT");
        assert_eq!(value["deletionStatus"], "ACTIVE");
        assert_eq!(
            value["retentionDependencyRefs"][0]["dependencyKind"],
            "UNRESOLVED_EXTERNAL_EFFECT"
        );
        let restored: ProviderRequestProvenance =
            serde_json::from_value(value).expect("deserialize");
        assert_eq!(restored, provenance);
    }

    #[test]
    fn capability_overrides_match_the_canonical_tokens() {
        let mut p = profile();
        p.capabilities
            .extend([Capability::StructuredOutput, Capability::ToolCalling]);
        p.capability_overrides.push(CapabilityOverride {
            capability: "structured_output".into(),
            enabled: false,
        });
        p.capability_overrides.push(CapabilityOverride {
            capability: "toolCalling".into(),
            enabled: false,
        });
        assert!(!p.supports(Capability::StructuredOutput));
        assert!(!p.supports(Capability::ToolCalling));
        assert!(p.supports(Capability::Text));
        assert_eq!(Capability::StructuredOutput.as_str(), "structured_output");
        assert_eq!(Capability::ToolCalling.as_str(), "tool_calling");
    }

    #[test]
    fn a_raw_header_value_is_rejected_but_a_reference_is_accepted() {
        let mut p = profile();
        p.custom_headers_secret_refs = vec!["keyring:nirman:provider:p1:header".into()];
        assert_eq!(p.validate(), Ok(()));
        p.custom_headers_secret_refs = vec!["Bearer abcdef".into()];
        assert_eq!(p.validate(), Err(ProfileDefect::RawCredentialInProfile));
    }

    #[test]
    fn userinfo_in_the_base_url_is_rejected_as_a_credential() {
        let mut p = profile();
        p.base_url = "https://user:secret@api.example.test/v1".into();
        assert_eq!(p.validate(), Err(ProfileDefect::RawCredentialInProfile));

        // An `@` outside the authority is ordinary URL content.
        p.base_url = "https://api.example.test/v1/@me".into();
        assert_eq!(p.validate(), Ok(()));
    }

    #[test]
    fn attention_reliability_profile_matches_the_canonical_block() {
        let attention = AttentionReliabilityProfile::default();
        assert_eq!(attention.source, AttentionProfileSource::Unprofiled);
        assert_eq!(
            attention.distractor_sensitivity,
            DistractorSensitivity::Unknown
        );
        assert_eq!(attention.confidence, AttentionConfidence::Low);

        let value = serde_json::to_value(&attention).expect("serialize");
        for field in [
            "profileId",
            "providerProfileId",
            "modelId",
            "source",
            "declaredContextTokens",
            "reliableLiteralSpanTokens",
            "reliableGistSpanTokens",
            "positionalRecall",
            "multiNeedleRecall",
            "distractorSensitivity",
            "postCompactionRetention",
            "toolResultRecallDecay",
            "supportsPrefixCaching",
            "supportsStructuredCache",
            "lastProbedAt",
            "probeFixtureId",
            "evidenceIds",
            "confidence",
        ] {
            assert!(
                value.get(field).is_some(),
                "SCHEMAS §1.18 field `{field}` is missing"
            );
        }
        assert_eq!(value["source"], "UNPROFILED");
        assert_eq!(value["confidence"], "LOW");
        assert_eq!(value["distractorSensitivity"], "UNKNOWN");

        let cell = RecallCell {
            fill_bucket: 0.5,
            position_bucket: PositionBucket::Middle,
            literal_pass_rate: 0.9,
            gist_pass_rate: 0.8,
            samples: 10,
        };
        let cell_value = serde_json::to_value(&cell).expect("serialize");
        assert_eq!(cell_value["positionBucket"], "MIDDLE");
        assert_eq!(
            serde_json::from_value::<RecallCell>(cell_value).expect("deserialize"),
            cell
        );
    }

    #[test]
    fn retryability_follows_the_failure_class() {
        assert!(
            ProviderFailure::Transport {
                detail: String::new()
            }
            .is_retryable()
        );
        assert!(
            !ProviderFailure::TransportUnknown {
                detail: String::new()
            }
            .is_retryable()
        );
        assert!(!ProviderFailure::Cancelled.is_retryable());
        assert!(!ProviderFailure::Timeout { timeout_ms: 5 }.is_retryable());
        assert!(
            !ProviderFailure::Authentication {
                status: Some(401),
                detail: String::new()
            }
            .is_retryable()
        );
    }
}
