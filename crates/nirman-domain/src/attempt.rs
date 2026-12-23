//! `ProviderRequestAttempt` (SCHEMAS §2.131, TA §24.6).
//!
//! M3 records attempt identity, state, timing, usage linkage, and the
//! `provenanceId` link to the TA §24.4 `ProviderRequestProvenance` record. The
//! provenance record itself is owned and persisted by the supervisor in the
//! execution ledger; the provider runtime derives the same deterministic
//! identity from the logical request rather than inventing lineage fields it
//! does not hold. Reconciliation evidence remains with the
//! `ExternalEffectCoordinator`, which M22 owns.

use serde::{Deserialize, Serialize};

/// Why an attempt was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RetryReason {
    /// The first attempt.
    Initial,
    /// Retried after a transient transport failure.
    TransientFailure,
    /// Retried after a rate limit.
    RateLimit,
    /// Continued a long response.
    Continuation,
    /// Retried after reconciliation resolved an unknown outcome.
    ReconciledRetry,
    /// Retried against another profile.
    Failover,
}

/// The attempt lifecycle (SCHEMAS §2.131).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AttemptState {
    /// Prepared but not transmitted.
    Prepared,
    /// Transmitted.
    Issued,
    /// Streaming a response.
    Streaming,
    /// Completed successfully.
    Completed,
    /// Failed with a known failure.
    Failed,
    /// Cancelled by the caller.
    Cancelled,
    /// Outcome not determined.
    Unknown,
    /// Being reconciled.
    Reconciling,
    /// Reconciled and classified.
    Resolved,
}

impl AttemptState {
    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prepared => "PREPARED",
            Self::Issued => "ISSUED",
            Self::Streaming => "STREAMING",
            Self::Completed => "COMPLETED",
            Self::Failed => "FAILED",
            Self::Cancelled => "CANCELLED",
            Self::Unknown => "UNKNOWN",
            Self::Reconciling => "RECONCILING",
            Self::Resolved => "RESOLVED",
        }
    }
}

/// One durable provider attempt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderRequestAttempt {
    /// Attempt identity.
    pub attempt_id: String,
    /// The TA §24.4 provenance record this attempt belongs to. The supervisor
    /// persists the record; the identity is derived from the logical request.
    pub provenance_id: String,
    /// The logical request identity.
    pub logical_request_id: String,
    /// One-based attempt number.
    pub attempt_number: u32,
    /// Why the attempt was made.
    pub retry_reason: RetryReason,
    /// The serving profile.
    pub provider_profile_id: String,
    /// The serving model.
    pub model_id: String,
    /// The external effect this attempt issued.
    pub external_effect_id: String,
    /// The `ModelRequest` identity.
    pub model_request_id: String,
    /// The provider-issued request identity, when one was returned.
    pub provider_request_id: Option<String>,
    /// The background operation, when the attempt belongs to one.
    pub background_operation_id: Option<String>,
    /// Usage records produced by the attempt.
    pub usage_record_ids: Vec<String>,
    /// The provider response identity.
    pub response_id: Option<String>,
    /// Attempt state.
    pub attempt_state: AttemptState,
    /// The terminal `ModelEvent`, once streaming exists.
    pub terminal_model_event_ref: Option<String>,
    /// Reconciliation evidence, when an unknown outcome was resolved.
    pub reconciliation_evidence_refs: Vec<String>,
    /// Start time, epoch seconds.
    pub started_at: u64,
    /// Completion time, epoch seconds.
    pub completed_at: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attempt() -> ProviderRequestAttempt {
        ProviderRequestAttempt {
            attempt_id: "attempt-1".into(),
            provenance_id: "prov-1".into(),
            logical_request_id: "req-1".into(),
            attempt_number: 1,
            retry_reason: RetryReason::Initial,
            provider_profile_id: "profile-1".into(),
            model_id: "model-1".into(),
            external_effect_id: "effect-1".into(),
            model_request_id: "req-1".into(),
            provider_request_id: None,
            background_operation_id: None,
            usage_record_ids: Vec::new(),
            response_id: None,
            attempt_state: AttemptState::Prepared,
            terminal_model_event_ref: None,
            reconciliation_evidence_refs: Vec::new(),
            started_at: 1,
            completed_at: None,
        }
    }

    #[test]
    fn provenance_id_is_a_required_string_on_the_wire() {
        let value = serde_json::to_value(attempt()).expect("serialize");
        assert_eq!(
            value["provenanceId"], "prov-1",
            "SCHEMAS §2.131 declares provenanceId: string, never null"
        );
        assert!(value["provenanceId"].is_string());
        let restored: ProviderRequestAttempt = serde_json::from_value(value).expect("deserialize");
        assert_eq!(restored.provenance_id, "prov-1");
    }

    #[test]
    fn an_attempt_without_a_provenance_id_does_not_deserialize() {
        let mut value = serde_json::to_value(attempt()).expect("serialize");
        value
            .as_object_mut()
            .expect("object")
            .remove("provenanceId");
        assert!(
            serde_json::from_value::<ProviderRequestAttempt>(value).is_err(),
            "the canonical record requires provenanceId"
        );
    }
}
