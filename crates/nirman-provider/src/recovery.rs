//! Provider failure classification and the next-attempt decision
//! (TA §24.6, §48.3; BS §8.2).
//!
//! Every provider failure is classified before anything is retried. The
//! classes keep apart what a single "retryable" flag conflates:
//!
//! - a transient failure or a rate limit may be retried with backoff;
//! - a timeout or a post-send transport failure leaves the external effect
//!   **unknown**, so it is reconciled before any retry (TA §36.4);
//! - a context overflow is answered by compaction or reassembly, never by
//!   silently dropping required instructions (TA §24.7);
//! - an unsupported capability or configuration is answered by selecting an
//!   approved alternate profile (TA §48.3);
//! - an authentication failure blocks the provider, and a malformed response
//!   is rejected as untrusted output.
//!
//! Retry backoff is a technical liveness policy from [`RetryPolicy`], not an
//! AI-usage budget: no decision here reads token, request, monetary, reasoning,
//! or elapsed-time telemetry (ADR-218; BS §72).

use nirman_domain::attempt::RetryReason;
use nirman_domain::provider::{ProviderFailure, RetryPolicy};

/// The typed class of one provider failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureClass {
    /// A transient failure or rate limit: retry with backoff.
    Retryable,
    /// The request exceeded the provider's context capacity: compact or
    /// reassemble before retrying.
    ContextOverflow,
    /// The external effect is unknown: reconcile before any retry.
    ReconcileRequired,
    /// The profile cannot serve the request: select an approved alternate.
    FailoverEligible,
    /// The failure is not retried as-is.
    Terminal,
    /// The caller cancelled.
    Cancelled,
}

/// The decision for the next attempt under a retry policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextAttempt {
    /// Retry the same logical request after a delay.
    Retry {
        /// Backoff before the retry, milliseconds.
        delay_ms: u64,
        /// Why the attempt is retried.
        retry_reason: RetryReason,
    },
    /// Reconcile the unknown external effect first; retry only after the
    /// reconciliation resolves it.
    Reconcile {
        /// The retry reason to record once reconciliation permits it.
        retry_reason: RetryReason,
    },
    /// Compact or reassemble the context, then issue a new request.
    Compact,
    /// Select another approved provider/model under the same logical request
    /// only when retry-equivalence still holds.
    Failover,
    /// Do not retry this attempt.
    Stop,
    /// The caller cancelled; nothing is retried.
    Cancelled,
}

/// Markers a provider uses for a context-capacity rejection.
///
/// A provider reports this as an ordinary 400-family error, so the text is the
/// only signal available. The list is deliberately specific: a generic
/// "invalid request" is not an overflow.
const CONTEXT_OVERFLOW_MARKERS: [&str; 11] = [
    "context_length_exceeded",
    "context length",
    "context window",
    "maximum context",
    "prompt is too long",
    "too many tokens",
    "input is too long",
    "exceeds the model",
    "request too large",
    "reduce the length of the messages",
    "string too long",
];

/// Whether the failure means the request exceeded the provider's context
/// capacity.
pub fn is_context_overflow(failure: &ProviderFailure) -> bool {
    let detail = failure.detail().to_ascii_lowercase();
    CONTEXT_OVERFLOW_MARKERS
        .iter()
        .any(|marker| detail.contains(marker))
}

/// Classify one failure into its typed class.
pub fn classify_failure(failure: &ProviderFailure) -> FailureClass {
    match failure {
        ProviderFailure::RateLimited { .. } | ProviderFailure::Transport { .. } => {
            FailureClass::Retryable
        }
        ProviderFailure::Timeout { .. } | ProviderFailure::TransportUnknown { .. } => {
            FailureClass::ReconcileRequired
        }
        ProviderFailure::Cancelled => FailureClass::Cancelled,
        ProviderFailure::Authentication { .. } => FailureClass::Terminal,
        ProviderFailure::Configuration { .. } => FailureClass::FailoverEligible,
        ProviderFailure::InvalidResponse { .. } if is_context_overflow(failure) => {
            FailureClass::ContextOverflow
        }
        ProviderFailure::InvalidResponse { .. } => FailureClass::Terminal,
    }
}

/// Whether the failure leaves the external effect unknown and therefore blocks
/// a retry until reconciliation resolves it.
pub fn requires_reconciliation(failure: &ProviderFailure) -> bool {
    classify_failure(failure) == FailureClass::ReconcileRequired
}

/// Whether the failure means the provider is blocked and must not be looped
/// against (TA §48.3).
pub fn blocks_provider(failure: &ProviderFailure) -> bool {
    matches!(failure, ProviderFailure::Authentication { .. })
}

/// The exponential backoff for the attempt that just failed.
///
/// `attempt_number` is one-based. The result is capped by
/// `RetryPolicy.max_backoff_seconds`, so a long-running retry sequence never
/// grows without bound.
pub fn backoff_ms(policy: &RetryPolicy, attempt_number: u32) -> u64 {
    let exponent = attempt_number.saturating_sub(1).min(32) as i32;
    let multiplier = policy.backoff_multiplier.max(1.0);
    let raw = policy.initial_backoff_seconds.max(0.0) * multiplier.powi(exponent);
    let capped = raw.min(policy.max_backoff_seconds.max(0.0));
    (f64::from(capped) * 1000.0).ceil() as u64
}

/// The retry-after the provider asked for, when it stated one.
fn provider_retry_after_ms(failure: &ProviderFailure) -> Option<u64> {
    match failure {
        ProviderFailure::RateLimited { retry_after_ms, .. } => *retry_after_ms,
        _ => None,
    }
}

/// Decide what to do after one failed attempt.
///
/// The retry count in `RetryPolicy.max_retries` is a technical retry bound
/// (how many times one logical request may be re-issued), not an AI-usage
/// budget: exhausting it is a `Stop` for this attempt, and the caller decides
/// whether to change strategy.
pub fn plan_next_attempt(
    policy: &RetryPolicy,
    attempt_number: u32,
    failure: &ProviderFailure,
) -> NextAttempt {
    match classify_failure(failure) {
        FailureClass::Cancelled => NextAttempt::Cancelled,
        FailureClass::Terminal => NextAttempt::Stop,
        FailureClass::ReconcileRequired => NextAttempt::Reconcile {
            retry_reason: RetryReason::ReconciledRetry,
        },
        FailureClass::ContextOverflow => NextAttempt::Compact,
        FailureClass::FailoverEligible => NextAttempt::Failover,
        FailureClass::Retryable => {
            // `attempt_number` is the attempt that failed; the retries already
            // used are the ones before it.
            if attempt_number.saturating_sub(1) >= policy.max_retries {
                return NextAttempt::Stop;
            }
            let delay_ms = provider_retry_after_ms(failure)
                .unwrap_or_else(|| backoff_ms(policy, attempt_number));
            let retry_reason = match failure {
                ProviderFailure::RateLimited { .. } => RetryReason::RateLimit,
                _ => RetryReason::TransientFailure,
            };
            NextAttempt::Retry {
                delay_ms,
                retry_reason,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FailureClass, NextAttempt, backoff_ms, blocks_provider, classify_failure,
        is_context_overflow, plan_next_attempt, requires_reconciliation,
    };
    use nirman_domain::attempt::RetryReason;
    use nirman_domain::provider::{ProviderFailure, RetryPolicy};

    fn policy() -> RetryPolicy {
        RetryPolicy {
            max_retries: 3,
            initial_backoff_seconds: 1.0,
            max_backoff_seconds: 10.0,
            backoff_multiplier: 2.0,
        }
    }

    #[test]
    fn backoff_grows_exponentially_and_is_capped() {
        let policy = policy();
        assert_eq!(backoff_ms(&policy, 1), 1_000);
        assert_eq!(backoff_ms(&policy, 2), 2_000);
        assert_eq!(backoff_ms(&policy, 3), 4_000);
        assert_eq!(backoff_ms(&policy, 5), 10_000, "capped at the ceiling");
        assert_eq!(backoff_ms(&policy, 500), 10_000, "no overflow");
    }

    #[test]
    fn a_rate_limit_honours_the_provider_wait() {
        let failure = ProviderFailure::RateLimited {
            retry_after_ms: Some(7_500),
            detail: "slow down".into(),
        };
        assert_eq!(classify_failure(&failure), FailureClass::Retryable);
        assert_eq!(
            plan_next_attempt(&policy(), 1, &failure),
            NextAttempt::Retry {
                delay_ms: 7_500,
                retry_reason: RetryReason::RateLimit,
            }
        );
    }

    #[test]
    fn a_pre_send_transport_failure_retries_with_backoff() {
        let failure = ProviderFailure::Transport {
            detail: "connection refused".into(),
        };
        assert_eq!(
            plan_next_attempt(&policy(), 2, &failure),
            NextAttempt::Retry {
                delay_ms: 2_000,
                retry_reason: RetryReason::TransientFailure,
            }
        );
    }

    #[test]
    fn a_timeout_requires_reconciliation_before_any_retry() {
        let failure = ProviderFailure::Timeout { timeout_ms: 1_000 };
        assert!(requires_reconciliation(&failure));
        assert_eq!(
            plan_next_attempt(&policy(), 1, &failure),
            NextAttempt::Reconcile {
                retry_reason: RetryReason::ReconciledRetry,
            }
        );
    }

    #[test]
    fn a_post_send_transport_failure_requires_reconciliation() {
        let failure = ProviderFailure::TransportUnknown {
            detail: "connection reset".into(),
        };
        assert!(requires_reconciliation(&failure));
    }

    #[test]
    fn an_authentication_failure_blocks_the_provider() {
        let failure = ProviderFailure::Authentication {
            status: Some(401),
            detail: "bad key".into(),
        };
        assert!(blocks_provider(&failure));
        assert_eq!(classify_failure(&failure), FailureClass::Terminal);
        assert_eq!(plan_next_attempt(&policy(), 1, &failure), NextAttempt::Stop);
    }

    #[test]
    fn a_context_overflow_compacts_instead_of_retrying_unchanged() {
        for detail in [
            "HTTP 400: context_length_exceeded",
            "This model's maximum context length is 128000 tokens",
            "prompt is too long: 200001 tokens",
        ] {
            let failure = ProviderFailure::InvalidResponse {
                detail: detail.into(),
            };
            assert!(is_context_overflow(&failure), "{detail}");
            assert_eq!(
                plan_next_attempt(&policy(), 1, &failure),
                NextAttempt::Compact
            );
        }
    }

    #[test]
    fn an_ordinary_malformed_response_is_terminal_not_an_overflow() {
        let failure = ProviderFailure::InvalidResponse {
            detail: "response is not a JSON object".into(),
        };
        assert!(!is_context_overflow(&failure));
        assert_eq!(plan_next_attempt(&policy(), 1, &failure), NextAttempt::Stop);
    }

    #[test]
    fn a_configuration_failure_fails_over() {
        let failure = ProviderFailure::Configuration {
            detail: "profile does not declare vision".into(),
        };
        assert_eq!(
            plan_next_attempt(&policy(), 1, &failure),
            NextAttempt::Failover
        );
    }

    #[test]
    fn retries_stop_at_the_policy_bound() {
        let failure = ProviderFailure::Transport {
            detail: "reset".into(),
        };
        let policy = policy();
        assert!(matches!(
            plan_next_attempt(&policy, 3, &failure),
            NextAttempt::Retry { .. }
        ));
        assert_eq!(plan_next_attempt(&policy, 4, &failure), NextAttempt::Stop);
    }

    #[test]
    fn a_cancelled_request_is_never_retried() {
        let failure = ProviderFailure::Cancelled;
        assert_eq!(
            plan_next_attempt(&policy(), 1, &failure),
            NextAttempt::Cancelled
        );
    }
}
