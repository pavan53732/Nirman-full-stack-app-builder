//! Autonomous-build records for M31: the session-scoped `ContractDouble`
//! (build spec §76.5; TA §74.1; schemas §2.95), its typed fault scenarios
//! (schemas §2.132; ADR-258), and answer-or-proceed clarifications
//! (build spec §69.11; schemas §1.76; ADR-225).
//!
//! The supervisor owns and runs the double; workers never open it and never
//! reach it. These are field lists only: the policy and evidence authorities
//! decide reachability and what `DOUBLE_BACKED` evidence may count toward.

use serde::{Deserialize, Serialize};

/// The only evidence label a contract double may produce.
pub const DOUBLE_BACKED: &str = "DOUBLE_BACKED";

token_enum! {
    /// `ContractDouble.status` (schema §2.95).
    pub enum ContractDoubleStatus {
        /// The double is starting.
        Starting => "STARTING",
        /// The double is serving loopback requests.
        Serving => "SERVING",
        /// The double stopped.
        Stopped => "STOPPED",
        /// The double failed.
        Failed => "FAILED",
    }
}

token_enum! {
    /// `ContractDoubleScenario.faultMode` (schema §2.132): the fifteen closed
    /// fault modes of ADR-258.
    pub enum ContractDoubleFaultMode {
        /// A successful exchange.
        Success => "SUCCESS",
        /// A validation error.
        ValidationError => "VALIDATION_ERROR",
        /// Authentication failed.
        AuthenticationFailure => "AUTHENTICATION_FAILURE",
        /// Authorization failed.
        AuthorizationFailure => "AUTHORIZATION_FAILURE",
        /// Rate limited.
        RateLimit => "RATE_LIMIT",
        /// Retry after a delay.
        RetryAfter => "RETRY_AFTER",
        /// Timed out.
        Timeout => "TIMEOUT",
        /// Disconnected before headers.
        DisconnectBeforeHeaders => "DISCONNECT_BEFORE_HEADERS",
        /// Disconnected during the body.
        DisconnectDuringBody => "DISCONNECT_DURING_BODY",
        /// Malformed response.
        MalformedResponse => "MALFORMED_RESPONSE",
        /// Partial response.
        PartialResponse => "PARTIAL_RESPONSE",
        /// Duplicate response.
        DuplicateResponse => "DUPLICATE_RESPONSE",
        /// Out-of-order response.
        OutOfOrderResponse => "OUT_OF_ORDER_RESPONSE",
        /// The submission outcome is unknown.
        UnknownSubmissionOutcome => "UNKNOWN_SUBMISSION_OUTCOME",
        /// The schema evolved.
        SchemaEvolution => "SCHEMA_EVOLUTION",
    }
}

token_enum! {
    /// `ClarificationRecord.category` (schema §1.76).
    pub enum ClarificationCategory {
        /// The primary goal.
        PrimaryGoal => "PRIMARY_GOAL",
        /// Navigation structure.
        NavigationStructure => "NAVIGATION_STRUCTURE",
        /// Distinguishing behavior.
        DistinguishingBehavior => "DISTINGUISHING_BEHAVIOR",
        /// Security or personal data.
        SecurityOrPersonalData => "SECURITY_OR_PERSONAL_DATA",
    }
}

token_enum! {
    /// `ClarificationRecord.defaultBasis` (schema §1.76).
    pub enum DefaultBasis {
        /// The conservative default.
        Conservative => "CONSERVATIVE",
        /// The conventional default.
        Conventional => "CONVENTIONAL",
        /// Derived from a reference.
        DerivedFromReference => "DERIVED_FROM_REFERENCE",
    }
}

token_enum! {
    /// `ClarificationRecord.outcome` (schema §1.76).
    pub enum ClarificationOutcome {
        /// The user answered.
        Answered => "ANSWERED",
        /// The recorded default was used after the wait policy.
        ProceededOnDefault => "PROCEEDED_ON_DEFAULT",
        /// A user decision is required.
        UserRequired => "USER_REQUIRED",
        /// The question was withdrawn.
        Withdrawn => "WITHDRAWN",
    }
}

token_enum! {
    /// The automatic paths a clarification may evaluate (schema §1.76).
    pub enum AutomaticPath {
        /// Screen-model perception.
        ScreenModelPerception => "SCREEN_MODEL_PERCEPTION",
        /// Screen-graph derivation.
        ScreenGraphDerivation => "SCREEN_GRAPH_DERIVATION",
        /// Device-hygiene dialog handling.
        DeviceHygieneDialogHandling => "DEVICE_HYGIENE_DIALOG_HANDLING",
        /// Golden-snapshot determinism.
        GoldenSnapshotDeterminism => "GOLDEN_SNAPSHOT_DETERMINISM",
        /// Clarification answer-or-proceed.
        ClarificationAnswerOrProceed => "CLARIFICATION_ANSWER_OR_PROCEED",
        /// Contract-double-backed service.
        ContractDoubleBackedService => "CONTRACT_DOUBLE_BACKED_SERVICE",
        /// Repair pattern before reasoning.
        RepairPatternBeforeReasoning => "REPAIR_PATTERN_BEFORE_REASONING",
        /// Single-writer shared surface.
        SingleWriterSharedSurface => "SINGLE_WRITER_SHARED_SURFACE",
        /// Preview validation device rule.
        PreviewValidationDeviceRule => "PREVIEW_VALIDATION_DEVICE_RULE",
    }
}

token_enum! {
    /// The reason an automatic path did not apply (schema §1.76).
    pub enum AutomaticPathReason {
        /// Unavailable.
        Unavailable => "UNAVAILABLE",
        /// Unauthorized.
        Unauthorized => "UNAUTHORIZED",
        /// Unsafe.
        Unsafe => "UNSAFE",
        /// Attempted but unsuccessful.
        Unsuccessful => "UNSUCCESSFUL",
    }
}

/// One evaluated automatic path (schema §1.76).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AutomaticPathAttempt {
    /// `path` field of the canonical record.
    pub path: AutomaticPath,
    /// `reason` field of the canonical record.
    pub reason: AutomaticPathReason,
    /// `detail` field of the canonical record.
    pub detail: String,
}

/// The session-scoped contract double (schema §2.95; TA §74.1; ADR-225).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContractDouble {
    /// `contractDoubleId` field of the canonical record.
    pub contract_double_id: String,
    /// `sessionId` field of the canonical record.
    pub session_id: String,
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `integrationId` field of the canonical record.
    pub integration_id: String,
    /// `requestSchemaRef` field of the canonical record.
    pub request_schema_ref: String,
    /// `responseSchemaRef` field of the canonical record.
    pub response_schema_ref: String,
    /// `errorSchemaRef` field of the canonical record.
    pub error_schema_ref: String,
    /// `listenAddress` field of the canonical record: loopback only.
    pub listen_address: String,
    /// `listenPort` field of the canonical record.
    pub listen_port: u16,
    /// `guestEndpoint` field of the canonical record.
    pub guest_endpoint: String,
    /// `fixtureSetRef` field of the canonical record.
    pub fixture_set_ref: String,
    /// `recordedExchangeCount` field of the canonical record.
    pub recorded_exchange_count: u64,
    /// `evidenceLabel` field of the canonical record: exactly `DOUBLE_BACKED`.
    pub evidence_label: String,
    /// `status` field of the canonical record.
    pub status: ContractDoubleStatus,
    /// `startedAt` field of the canonical record.
    pub started_at: String,
    /// `stoppedAt` field of the canonical record.
    pub stopped_at: Option<String>,
}

impl ContractDouble {
    /// The double binds loopback only (TA §74.1); any other address is a
    /// construction defect, not a deployment option.
    pub fn is_loopback_only(&self) -> bool {
        matches!(
            self.listen_address.as_str(),
            "127.0.0.1" | "localhost" | "::1" | "[::1]"
        )
    }

    /// The evidence label is fixed; a double cannot mint another one.
    pub fn evidence_label_is_canonical(&self) -> bool {
        self.evidence_label == DOUBLE_BACKED
    }
}

/// One typed scenario for a contract double (schema §2.132; ADR-258).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContractDoubleScenario {
    /// `scenarioId` field of the canonical record.
    pub scenario_id: String,
    /// `contractDoubleId` field of the canonical record.
    pub contract_double_id: String,
    /// `integrationId` field of the canonical record.
    pub integration_id: String,
    /// `requestMatcherRef` field of the canonical record.
    pub request_matcher_ref: String,
    /// `responseSchemaRef` field of the canonical record.
    pub response_schema_ref: String,
    /// `responseFixtureRef` field of the canonical record.
    pub response_fixture_ref: String,
    /// `faultMode` field of the canonical record.
    pub fault_mode: ContractDoubleFaultMode,
    /// `deterministicClock` field of the canonical record: the deterministic
    /// clock identity the scenario runs under.
    pub deterministic_clock: String,
    /// `latencyProfile` field of the canonical record.
    pub latency_profile: String,
    /// `invocationLimit` field of the canonical record.
    pub invocation_limit: Option<u32>,
    /// `expectedClientBehavior` field of the canonical record.
    pub expected_client_behavior: String,
    /// `coveredRequirementIds` field of the canonical record.
    pub covered_requirement_ids: Vec<String>,
    /// `evidenceLabel` field of the canonical record: exactly `DOUBLE_BACKED`.
    pub evidence_label: String,
}

impl ContractDoubleScenario {
    /// The evidence label is fixed; a scenario cannot mint another one.
    pub fn evidence_label_is_canonical(&self) -> bool {
        self.evidence_label == DOUBLE_BACKED
    }
}

/// A question, its default, and what actually happened (schema §1.76;
/// build spec §69.11).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClarificationRecord {
    /// `clarificationId` field of the canonical record.
    pub clarification_id: String,
    /// `sessionId` field of the canonical record.
    pub session_id: String,
    /// `taskId` field of the canonical record.
    pub task_id: String,
    /// `category` field of the canonical record.
    pub category: ClarificationCategory,
    /// `question` field of the canonical record.
    pub question: String,
    /// `options` field of the canonical record.
    pub options: Vec<String>,
    /// `recordedDefault` field of the canonical record.
    pub recorded_default: String,
    /// `defaultBasis` field of the canonical record.
    pub default_basis: DefaultBasis,
    /// `dependentRequirementIds` field of the canonical record.
    pub dependent_requirement_ids: Vec<String>,
    /// `askedAt` field of the canonical record.
    pub asked_at: String,
    /// `answerWaitPolicyId` field of the canonical record.
    pub answer_wait_policy_id: String,
    /// `answeredAt` field of the canonical record.
    pub answered_at: Option<String>,
    /// `answer` field of the canonical record.
    pub answer: Option<String>,
    /// `outcome` field of the canonical record.
    pub outcome: ClarificationOutcome,
    /// `automaticPathsAttempted` field of the canonical record: required when
    /// the outcome is `USER_REQUIRED`, otherwise absent.
    pub automatic_paths_attempted: Vec<AutomaticPathAttempt>,
    /// `proceededAt` field of the canonical record.
    pub proceeded_at: Option<String>,
    /// `replanDirectiveId` field of the canonical record.
    pub replan_directive_id: Option<String>,
    /// `createdAt` field of the canonical record.
    pub created_at: String,
}

impl ClarificationRecord {
    /// `automaticPathsAttempted` is present exactly for `USER_REQUIRED`.
    pub fn automatic_paths_are_consistent(&self) -> bool {
        match self.outcome {
            ClarificationOutcome::UserRequired => !self.automatic_paths_attempted.is_empty(),
            _ => self.automatic_paths_attempted.is_empty(),
        }
    }

    /// A proceeded-on-default outcome carries the proceeding timestamp.
    pub fn proceeded_on_default(&self) -> bool {
        self.outcome == ClarificationOutcome::ProceededOnDefault && self.proceeded_at.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_fifteen_fault_modes_are_present_and_exact() {
        assert_eq!(ContractDoubleFaultMode::ALL.len(), 15);
        assert_eq!(
            ContractDoubleFaultMode::DisconnectBeforeHeaders.as_str(),
            "DISCONNECT_BEFORE_HEADERS"
        );
        assert_eq!(
            ContractDoubleFaultMode::parse("SCHEMA_EVOLUTION"),
            Some(ContractDoubleFaultMode::SchemaEvolution)
        );
        assert_eq!(ContractDoubleFaultMode::parse("SUCCESS "), None);
    }

    #[test]
    fn all_nine_automatic_paths_are_present_and_exact() {
        assert_eq!(AutomaticPath::ALL.len(), 9);
        for path in AutomaticPath::ALL {
            assert_eq!(AutomaticPath::parse(path.as_str()), Some(*path));
        }
    }

    #[test]
    fn a_double_is_loopback_only_and_double_backed() {
        let double = ContractDouble {
            listen_address: "127.0.0.1".into(),
            evidence_label: DOUBLE_BACKED.into(),
            ..ContractDouble::default()
        };
        assert!(double.is_loopback_only());
        assert!(double.evidence_label_is_canonical());

        let remote = ContractDouble {
            listen_address: "0.0.0.0".into(),
            evidence_label: "OBSERVED".into(),
            ..ContractDouble::default()
        };
        assert!(!remote.is_loopback_only());
        assert!(!remote.evidence_label_is_canonical());
    }

    #[test]
    fn clarification_automatic_paths_are_consistent_with_the_outcome() {
        let mut record = ClarificationRecord::default();
        assert!(record.automatic_paths_are_consistent());
        record.outcome = ClarificationOutcome::UserRequired;
        assert!(!record.automatic_paths_are_consistent());
        record.automatic_paths_attempted = vec![AutomaticPathAttempt {
            path: AutomaticPath::ScreenGraphDerivation,
            reason: AutomaticPathReason::Unavailable,
            detail: "no graph".into(),
        }];
        assert!(record.automatic_paths_are_consistent());
    }

    #[test]
    fn proceeding_on_default_requires_the_timestamp() {
        let mut record = ClarificationRecord {
            outcome: ClarificationOutcome::ProceededOnDefault,
            ..ClarificationRecord::default()
        };
        assert!(!record.proceeded_on_default());
        record.proceeded_at = Some("2026-01-01T00:00:00Z".into());
        assert!(record.proceeded_on_default());
    }
}
