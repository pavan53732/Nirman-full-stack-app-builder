//! Capability routing and approved-model fallback (BS §8.2; TA §24.2, §24.3,
//! §48.3, §72).
//!
//! Selection is deterministic and evidence-shaped: a profile is eligible only
//! when it is enabled, its circuit admits an attempt, and it can actually serve
//! every requirement. Among eligible profiles, ranking prefers an exact
//! reasoning-effort match, then the larger measured reliable recall span, then
//! the larger declared context, and finally a stable identity, so the same
//! inputs always choose the same profile.
//!
//! Nothing here is a usage budget. A requirement is a capability or a physical
//! capacity, and a profile that cannot satisfy it is rejected with a typed
//! reason rather than being silently downgraded (ADR-218; ADR-219).

use nirman_domain::provider::{
    AttentionReliabilityProfile, Capability, CircuitState, ProviderProfile, ReasoningEffort,
    TriState,
};

/// What a request needs from a provider/model.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelRequirements {
    /// Capabilities the request cannot run without.
    pub required_capabilities: Vec<Capability>,
    /// The minimum reasoning effort the step requires.
    pub minimum_reasoning_effort: Option<ReasoningEffort>,
    /// Whether provider-native reasoning is required.
    pub requires_native_reasoning: bool,
    /// Whether reasoning must continue across provider requests.
    pub requires_continuation: bool,
    /// The context the request must fit, in tokens.
    pub required_context_tokens: Option<usize>,
    /// The reliable literal recall span the step requires, in tokens
    /// (BS §53.11).
    pub required_reliable_span_tokens: Option<usize>,
}

/// Why one profile cannot serve a requirement set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RejectionReason {
    /// The profile is disabled.
    Disabled,
    /// The profile's circuit is open.
    CircuitOpen,
    /// A required capability is not declared.
    MissingCapability(Capability),
    /// Native reasoning is required but not supported.
    NativeReasoningUnsupported,
    /// Continuation is required but not supported (or unknown).
    ContinuationUnsupported,
    /// The profile cannot represent the required reasoning effort.
    ReasoningEffortUnsupported {
        /// The required effort.
        required: ReasoningEffort,
        /// The effort levels the profile accepts.
        supported: Vec<ReasoningEffort>,
    },
    /// The declared context capacity is below the requirement.
    InsufficientContext {
        /// The requirement.
        required: usize,
        /// The declared capacity.
        declared: usize,
    },
    /// The measured reliable recall span is below the requirement, or the
    /// profile is unprofiled.
    InsufficientReliableSpan {
        /// The requirement.
        required: usize,
        /// The measured span, when one exists.
        measured: Option<usize>,
    },
}

impl RejectionReason {
    /// A stable machine-readable code.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Disabled => "PROFILE_DISABLED",
            Self::CircuitOpen => "PROFILE_CIRCUIT_OPEN",
            Self::MissingCapability(_) => "PROFILE_MISSING_CAPABILITY",
            Self::NativeReasoningUnsupported => "PROFILE_NO_NATIVE_REASONING",
            Self::ContinuationUnsupported => "PROFILE_NO_CONTINUATION",
            Self::ReasoningEffortUnsupported { .. } => "PROFILE_EFFORT_UNSUPPORTED",
            Self::InsufficientContext { .. } => "PROFILE_CONTEXT_TOO_SMALL",
            Self::InsufficientReliableSpan { .. } => "PROFILE_RECALL_SPAN_TOO_SMALL",
        }
    }
}

/// One rejected profile and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRejection {
    /// The rejected profile.
    pub provider_profile_id: String,
    /// The first reason it was rejected, in evaluation order.
    pub reason: RejectionReason,
}

/// No profile can serve the requirements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingGap {
    /// Every candidate profile with its rejection reason.
    pub rejections: Vec<ProfileRejection>,
}

impl std::fmt::Display for RoutingGap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let summary = self
            .rejections
            .iter()
            .map(|rejection| {
                format!(
                    "{}: {}",
                    rejection.provider_profile_id,
                    rejection.reason.code()
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        write!(
            f,
            "no approved provider profile can serve the request ({summary})"
        )
    }
}

impl std::error::Error for RoutingGap {}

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

/// Evaluate one profile against a requirement set.
pub fn evaluate(
    profile: &ProviderProfile,
    requirements: &ModelRequirements,
) -> Result<(), RejectionReason> {
    if !profile.enabled {
        return Err(RejectionReason::Disabled);
    }
    if profile.provider_circuit_state == CircuitState::Open {
        return Err(RejectionReason::CircuitOpen);
    }
    for capability in &requirements.required_capabilities {
        if !profile.supports(*capability) {
            return Err(RejectionReason::MissingCapability(*capability));
        }
    }
    if requirements.requires_native_reasoning
        && profile
            .reasoning_capability_profile
            .supports_native_reasoning
            != TriState::True
    {
        return Err(RejectionReason::NativeReasoningUnsupported);
    }
    if requirements.requires_continuation
        && profile.reasoning_capability_profile.supports_continuation != TriState::True
    {
        return Err(RejectionReason::ContinuationUnsupported);
    }
    if let Some(required) = requirements.minimum_reasoning_effort {
        let supported = &profile.reasoning_capability_profile.supported_effort_levels;
        if supported.is_empty() {
            return Err(RejectionReason::ReasoningEffortUnsupported {
                required,
                supported: Vec::new(),
            });
        }
        // A profile satisfies a minimum when it can represent that level or a
        // higher one; a lower level is not a silent downgrade.
        if !supported
            .iter()
            .any(|effort| effort_rank(*effort) >= effort_rank(required))
        {
            return Err(RejectionReason::ReasoningEffortUnsupported {
                required,
                supported: supported.clone(),
            });
        }
    }
    let attention: &AttentionReliabilityProfile = &profile.attention_capabilities;
    if let Some(required) = requirements.required_context_tokens
        && attention.declared_context_tokens < required
    {
        return Err(RejectionReason::InsufficientContext {
            required,
            declared: attention.declared_context_tokens,
        });
    }
    if let Some(required) = requirements.required_reliable_span_tokens {
        match attention.reliable_literal_span_tokens {
            Some(measured) if measured >= required => {}
            measured => {
                return Err(RejectionReason::InsufficientReliableSpan { required, measured });
            }
        }
    }
    Ok(())
}

/// How far the effort a profile would actually grant overshoots the minimum.
///
/// Zero is an exact representation, which is always preferred; otherwise the
/// smallest overshoot wins. It is only a tie-breaker among profiles that
/// already satisfy the minimum.
fn effort_preference(profile: &ProviderProfile, required: ReasoningEffort) -> usize {
    let supported = &profile.reasoning_capability_profile.supported_effort_levels;
    if supported.contains(&required) {
        return 0;
    }
    supported
        .iter()
        .copied()
        .filter(|effort| effort_rank(*effort) > effort_rank(required))
        .map(|effort| effort_rank(effort) - effort_rank(required))
        .min()
        .unwrap_or(usize::MAX)
}

/// The deterministic order among eligible profiles.
fn rank<'a>(
    profiles: impl Iterator<Item = &'a ProviderProfile>,
    requirements: &ModelRequirements,
) -> Vec<&'a ProviderProfile> {
    let mut eligible: Vec<&ProviderProfile> = profiles
        .filter(|profile| evaluate(profile, requirements).is_ok())
        .collect();
    eligible.sort_by(|left, right| {
        let effort = |profile: &ProviderProfile| match requirements.minimum_reasoning_effort {
            Some(required) => effort_preference(profile, required),
            None => 0,
        };
        let span = |profile: &ProviderProfile| {
            std::cmp::Reverse(profile.attention_capabilities.reliable_literal_span_tokens)
        };
        let context = |profile: &ProviderProfile| {
            std::cmp::Reverse(profile.attention_capabilities.declared_context_tokens)
        };
        effort(left)
            .cmp(&effort(right))
            .then_with(|| span(left).cmp(&span(right)))
            .then_with(|| context(left).cmp(&context(right)))
            .then_with(|| left.provider_profile_id.cmp(&right.provider_profile_id))
    });
    eligible
}

/// Select the best approved profile for a requirement set.
pub fn select_profile<'a>(
    profiles: &'a [ProviderProfile],
    requirements: &ModelRequirements,
) -> Result<&'a ProviderProfile, RoutingGap> {
    let ranked = rank(profiles.iter(), requirements);
    ranked.first().copied().ok_or_else(|| RoutingGap {
        rejections: profiles
            .iter()
            .filter_map(|profile| {
                evaluate(profile, requirements)
                    .err()
                    .map(|reason| ProfileRejection {
                        provider_profile_id: profile.provider_profile_id.clone(),
                        reason,
                    })
            })
            .collect(),
    })
}

/// The ordered fallback candidates after a failure, excluding the profiles
/// already tried.
///
/// A profile is never retried by this function; the caller owns the attempt
/// ledger and retry-equivalence check (TA §24.6).
pub fn fallback_order<'a>(
    profiles: &'a [ProviderProfile],
    requirements: &ModelRequirements,
    excluded: &[&str],
) -> Vec<&'a ProviderProfile> {
    rank(
        profiles
            .iter()
            .filter(|profile| !excluded.contains(&profile.provider_profile_id.as_str())),
        requirements,
    )
}

#[cfg(test)]
mod tests {
    use super::{
        ModelRequirements, RejectionReason, RoutingGap, evaluate, fallback_order, select_profile,
    };
    use nirman_domain::provider::{
        AttentionProfileSource, AttentionReliabilityProfile, Capability, CircuitState,
        CompatibilityMode, EffortParameterMapping, Protocol, ProviderProfile, ProviderStatus,
        ReasoningCapabilityProfile, ReasoningEffort, RequestSettings, TriState,
    };

    fn profile(id: &str, capabilities: &[Capability]) -> ProviderProfile {
        ProviderProfile {
            provider_profile_id: id.into(),
            display_name: id.into(),
            compatibility_mode: CompatibilityMode::OpenaiCompatible,
            protocol: Protocol::ChatCompletions,
            base_url: "https://api.example.test/v1".into(),
            api_key_secret_ref: "keyring:provider/p".into(),
            custom_headers_secret_refs: Vec::new(),
            model_id: format!("{id}-model"),
            vision_model_id: None,
            reasoning_model_id: None,
            organization_id: None,
            project_id: None,
            capabilities: capabilities.to_vec(),
            capability_overrides: Vec::new(),
            attention_capabilities: AttentionReliabilityProfile {
                provider_profile_id: id.into(),
                source: AttentionProfileSource::Unprofiled,
                declared_context_tokens: 200_000,
                reliable_literal_span_tokens: Some(64_000),
                ..AttentionReliabilityProfile::default()
            },
            reasoning_capability_profile: ReasoningCapabilityProfile {
                supports_native_reasoning: TriState::True,
                supported_effort_levels: vec![ReasoningEffort::Normal, ReasoningEffort::Deep],
                effort_parameter_mapping: vec![EffortParameterMapping {
                    effort_level: ReasoningEffort::Normal,
                    provider_parameters: serde_json::json!({ "reasoning": "low" }),
                }],
                supports_continuation: TriState::True,
                ..ReasoningCapabilityProfile::default()
            },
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

    fn requirements() -> ModelRequirements {
        ModelRequirements {
            required_capabilities: vec![Capability::Text, Capability::ToolCalling],
            minimum_reasoning_effort: Some(ReasoningEffort::Extended),
            requires_native_reasoning: true,
            requires_continuation: true,
            required_context_tokens: Some(128_000),
            required_reliable_span_tokens: Some(32_000),
        }
    }

    #[test]
    fn a_fully_capable_profile_is_selected() {
        let profiles = vec![profile("p1", &[Capability::Text, Capability::ToolCalling])];
        assert_eq!(
            select_profile(&profiles, &requirements())
                .expect("selectable")
                .provider_profile_id,
            "p1"
        );
    }

    #[test]
    fn a_missing_capability_rejects_the_profile() {
        let profiles = vec![profile("p1", &[Capability::Text])];
        let gap = select_profile(&profiles, &requirements()).expect_err("rejected");
        assert_eq!(
            gap,
            RoutingGap {
                rejections: vec![super::ProfileRejection {
                    provider_profile_id: "p1".into(),
                    reason: RejectionReason::MissingCapability(Capability::ToolCalling),
                }],
            }
        );
    }

    #[test]
    fn a_profile_that_cannot_represent_the_effort_is_rejected() {
        let mut only_low = profile("p1", &[Capability::Text, Capability::ToolCalling]);
        only_low
            .reasoning_capability_profile
            .supported_effort_levels = vec![ReasoningEffort::Normal];
        let gap = select_profile(&[only_low], &requirements()).expect_err("rejected");
        assert!(matches!(
            gap.rejections[0].reason,
            RejectionReason::ReasoningEffortUnsupported { .. }
        ));
    }

    #[test]
    fn an_open_circuit_and_a_disabled_profile_are_rejected() {
        let mut open = profile("open", &[Capability::Text, Capability::ToolCalling]);
        open.provider_circuit_state = CircuitState::Open;
        let mut disabled = profile("disabled", &[Capability::Text, Capability::ToolCalling]);
        disabled.enabled = false;
        let gap = select_profile(&[open, disabled], &requirements()).expect_err("rejected");
        assert_eq!(gap.rejections.len(), 2);
        assert_eq!(gap.rejections[0].reason, RejectionReason::CircuitOpen);
        assert_eq!(gap.rejections[1].reason, RejectionReason::Disabled);
    }

    #[test]
    fn an_unprofiled_model_cannot_serve_a_reliability_requirement() {
        let mut unprofiled = profile("p1", &[Capability::Text, Capability::ToolCalling]);
        unprofiled
            .attention_capabilities
            .reliable_literal_span_tokens = None;
        let gap = select_profile(&[unprofiled], &requirements()).expect_err("rejected");
        assert!(matches!(
            gap.rejections[0].reason,
            RejectionReason::InsufficientReliableSpan { measured: None, .. }
        ));
    }

    #[test]
    fn a_small_declared_context_is_rejected() {
        let mut small = profile("p1", &[Capability::Text, Capability::ToolCalling]);
        small.attention_capabilities.declared_context_tokens = 32_000;
        let gap = select_profile(&[small], &requirements()).expect_err("rejected");
        assert!(matches!(
            gap.rejections[0].reason,
            RejectionReason::InsufficientContext { .. }
        ));
    }

    #[test]
    fn the_larger_measured_span_wins_a_tie() {
        let mut narrow = profile("narrow", &[Capability::Text, Capability::ToolCalling]);
        narrow.attention_capabilities.reliable_literal_span_tokens = Some(40_000);
        let mut wide = profile("wide", &[Capability::Text, Capability::ToolCalling]);
        wide.attention_capabilities.reliable_literal_span_tokens = Some(90_000);
        let candidates = [narrow, wide];
        let selected = select_profile(&candidates, &requirements()).expect("selectable");
        assert_eq!(selected.provider_profile_id, "wide");
    }

    #[test]
    fn the_exact_effort_match_wins_over_a_higher_grant() {
        let mut exact = profile("exact", &[Capability::Text, Capability::ToolCalling]);
        exact.reasoning_capability_profile.supported_effort_levels =
            vec![ReasoningEffort::Normal, ReasoningEffort::Extended];
        let mut generous = profile("generous", &[Capability::Text, Capability::ToolCalling]);
        generous
            .reasoning_capability_profile
            .supported_effort_levels = vec![ReasoningEffort::Normal, ReasoningEffort::Exhaustive];
        // Both satisfy EXTENDED, but `exact` represents it directly.
        let candidates = [generous, exact];
        let selected = select_profile(&candidates, &requirements()).expect("selectable");
        assert_eq!(selected.provider_profile_id, "exact");
    }

    #[test]
    fn fallback_excludes_tried_profiles_and_keeps_the_order() {
        let profiles = vec![
            profile("a", &[Capability::Text, Capability::ToolCalling]),
            profile("b", &[Capability::Text, Capability::ToolCalling]),
        ];
        let order = fallback_order(&profiles, &requirements(), &["a"]);
        assert_eq!(order.len(), 1);
        assert_eq!(order[0].provider_profile_id, "b");
    }

    #[test]
    fn selection_is_deterministic_for_equal_profiles() {
        let profiles = vec![
            profile("z", &[Capability::Text, Capability::ToolCalling]),
            profile("a", &[Capability::Text, Capability::ToolCalling]),
        ];
        let first = select_profile(&profiles, &requirements())
            .expect("selectable")
            .provider_profile_id
            .clone();
        let second = select_profile(&profiles, &requirements())
            .expect("selectable")
            .provider_profile_id
            .clone();
        assert_eq!(first, second);
        assert_eq!(first, "a");
    }

    #[test]
    fn evaluation_does_not_read_usage_telemetry() {
        // A profile with no usage fields at all still evaluates on capability
        // alone: there is no budget input to read (ADR-218).
        let profile = profile("p1", &[Capability::Text, Capability::ToolCalling]);
        assert_eq!(evaluate(&profile, &requirements()), Ok(()));
    }
}
