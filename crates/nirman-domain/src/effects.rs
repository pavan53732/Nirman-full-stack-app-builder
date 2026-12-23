//! External-effect records and reconciliation state (SCHEMAS §2.32, TA §36.4).
//!
//! Every adapter that causes an effect outside the control plane records one of
//! these. An `UNKNOWN` outcome is never retried until reconciliation resolves it
//! (ADR-203 generalized by TA §36.4).

use serde::{Deserialize, Serialize};

/// How far an external effect progressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RequestState {
    /// Prepared but never transmitted.
    NotSent,
    /// Transmitted; no acknowledgement yet.
    Sent,
    /// Acknowledged by the external party.
    Acknowledged,
    /// The outcome cannot be determined.
    Unknown,
    /// The effect failed.
    Failed,
}

/// The reconciliation lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReconciliationState {
    /// Observed and verified success.
    KnownSuccess,
    /// Observed and verified failure.
    KnownFailure,
    /// Issued, outcome unconfirmed. Never retried in this state.
    Unknown,
    /// Being resolved by inspection or re-check.
    Reconciling,
    /// Deterministically classified.
    Resolved,
}

impl RequestState {
    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotSent => "NOT_SENT",
            Self::Sent => "SENT",
            Self::Acknowledged => "ACKNOWLEDGED",
            Self::Unknown => "UNKNOWN",
            Self::Failed => "FAILED",
        }
    }
}

impl ReconciliationState {
    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::KnownSuccess => "KNOWN_SUCCESS",
            Self::KnownFailure => "KNOWN_FAILURE",
            Self::Unknown => "UNKNOWN",
            Self::Reconciling => "RECONCILING",
            Self::Resolved => "RESOLVED",
        }
    }
}

/// Canonical `ExternalEffectRecord` (SCHEMAS §2.32).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalEffectRecord {
    /// Effect identity.
    pub effect_id: String,
    /// The operation class, for example `provider_request`.
    pub operation_type: String,
    /// The external target.
    pub target_identity: String,
    /// Fingerprint of the request material.
    pub request_fingerprint: String,
    /// The authority grant that permitted the effect.
    pub authority_grant_id: Option<String>,
    /// Idempotency key, when the effect admits one.
    pub idempotency_key: Option<String>,
    /// Request state.
    pub request_state: RequestState,
    /// The response identity, once known.
    pub response_reference: Option<String>,
    /// Compensation plan, when one exists.
    pub compensation_plan: Option<String>,
    /// Compensation state.
    pub compensation_state: Option<String>,
    /// The local transaction that issued the effect.
    pub local_transaction_id: Option<String>,
    /// Reconciliation state.
    pub reconciliation_state: ReconciliationState,
}

impl ExternalEffectRecord {
    /// True when an unchanged retry is permitted (TA §36.4).
    ///
    /// `RESOLVED` means reconciliation classified the outcome as success *or*
    /// failure, so it is not by itself proof that the effect did not land. A
    /// retry is permitted only for a concluded failure: `KNOWN_FAILURE`, or
    /// `RESOLVED` together with a `FAILED` request state. `UNKNOWN` and
    /// `RECONCILING` never retry, and neither does a resolved success.
    pub fn retry_permitted(&self) -> bool {
        match self.reconciliation_state {
            ReconciliationState::KnownFailure => true,
            ReconciliationState::Resolved => self.request_state == RequestState::Failed,
            ReconciliationState::KnownSuccess
            | ReconciliationState::Unknown
            | ReconciliationState::Reconciling => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect(
        request_state: RequestState,
        reconciliation_state: ReconciliationState,
    ) -> ExternalEffectRecord {
        ExternalEffectRecord {
            effect_id: "effect-1".into(),
            operation_type: "provider_request".into(),
            target_identity: "provider:profile-1".into(),
            request_fingerprint: "sha256:req".into(),
            authority_grant_id: None,
            idempotency_key: None,
            request_state,
            response_reference: None,
            compensation_plan: None,
            compensation_state: None,
            local_transaction_id: None,
            reconciliation_state,
        }
    }

    #[test]
    fn only_a_concluded_failure_permits_an_unchanged_retry() {
        assert!(effect(RequestState::Failed, ReconciliationState::KnownFailure).retry_permitted());
        assert!(effect(RequestState::Failed, ReconciliationState::Resolved).retry_permitted());

        // `RESOLVED` may classify a success, so it is not proof the effect did
        // not land; retrying it would duplicate the external effect (TA §36.4).
        assert!(
            !effect(RequestState::Acknowledged, ReconciliationState::Resolved).retry_permitted()
        );
        assert!(
            !effect(
                RequestState::Acknowledged,
                ReconciliationState::KnownSuccess
            )
            .retry_permitted()
        );
        assert!(!effect(RequestState::Sent, ReconciliationState::Unknown).retry_permitted());
        assert!(!effect(RequestState::Sent, ReconciliationState::Reconciling).retry_permitted());
    }

    #[test]
    fn state_tokens_match_the_canonical_enum() {
        // SCHEMAS §2.32 requestState / reconciliationState.
        assert_eq!(RequestState::NotSent.as_str(), "NOT_SENT");
        assert_eq!(RequestState::Sent.as_str(), "SENT");
        assert_eq!(RequestState::Acknowledged.as_str(), "ACKNOWLEDGED");
        assert_eq!(RequestState::Unknown.as_str(), "UNKNOWN");
        assert_eq!(RequestState::Failed.as_str(), "FAILED");
        assert_eq!(ReconciliationState::KnownSuccess.as_str(), "KNOWN_SUCCESS");
        assert_eq!(ReconciliationState::KnownFailure.as_str(), "KNOWN_FAILURE");
        assert_eq!(ReconciliationState::Unknown.as_str(), "UNKNOWN");
        assert_eq!(ReconciliationState::Reconciling.as_str(), "RECONCILING");
        assert_eq!(ReconciliationState::Resolved.as_str(), "RESOLVED");
    }
}
