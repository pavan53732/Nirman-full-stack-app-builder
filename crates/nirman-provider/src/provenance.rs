//! The provider layer's projection of `ProviderRequestProvenance`
//! (SCHEMAS §2.130, TA §24.4).
//!
//! The supervisor owns the durable provenance record in the execution ledger.
//! This module contributes every field the provider layer can actually source
//! from a [`ModelRequest`] and a [`ProviderProfile`], derives the same record
//! identity an attempt links to, and reports each required lineage field it
//! cannot source as a typed [`ProvenanceLineageGap`].
//!
//! It never fills a lineage field with an invented value. Optional schema
//! fields that the provider does not know stay `None`, which the schema already
//! models as an honest absence; required fields with no source are gaps, and a
//! record is only materialized when none remain.

use crate::client::{content_hash, provenance_identity, request_fingerprint};
use crate::request::ModelRequest;
use nirman_domain::provider::{
    DeletionStatus, LocalRetentionClass, PromptClass, Protocol, ProviderProfile,
    ProviderRequestProvenance,
};
use serde::{Deserialize, Serialize};

/// The `schemaVersion` written into a constructed provenance record.
pub const PROVENANCE_SCHEMA_VERSION: &str = "1";

/// A required `ProviderRequestProvenance` lineage field that has no source in
/// the provider layer.
///
/// A gap is reported, never filled: the provider runtime does not invent a
/// session, correlation, causation, prompt-contract, context, adapter-version,
/// privacy-envelope, or retention value it does not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProvenanceLineageGap {
    /// No `sessionId` on the request or in the supplied lineage.
    SessionId,
    /// No `correlationId` on the request or in the supplied lineage.
    CorrelationId,
    /// No `causationId` source exists outside the supplied lineage.
    CausationId,
    /// No `promptClass` source exists outside the supplied lineage.
    PromptClass,
    /// No `promptContractId` source exists outside the supplied lineage.
    PromptContractId,
    /// No `promptContractVersion` source exists outside the supplied lineage.
    PromptContractVersion,
    /// No `contextId` source exists outside the supplied lineage.
    ContextId,
    /// No `contextIntegrityHash` source exists outside the supplied lineage.
    ContextIntegrityHash,
    /// No `providerAdapterVersion` source exists outside the supplied lineage.
    ProviderAdapterVersion,
    /// The request declares no privacy label and the lineage supplies none.
    PrivacyClassification,
    /// No `providerContextEnvelopeRef` source exists outside the supplied
    /// lineage.
    ProviderContextEnvelopeRef,
    /// No `localRetentionClass` source exists outside the supplied lineage.
    LocalRetentionClass,
}

impl ProvenanceLineageGap {
    /// Every gap this crate can report, in canonical schema order.
    pub const ALL: [Self; 12] = [
        Self::SessionId,
        Self::CorrelationId,
        Self::CausationId,
        Self::PromptClass,
        Self::PromptContractId,
        Self::PromptContractVersion,
        Self::ContextId,
        Self::ContextIntegrityHash,
        Self::ProviderAdapterVersion,
        Self::PrivacyClassification,
        Self::ProviderContextEnvelopeRef,
        Self::LocalRetentionClass,
    ];

    /// The canonical camelCase field name from SCHEMAS §2.130.
    pub const fn field_name(self) -> &'static str {
        match self {
            Self::SessionId => "sessionId",
            Self::CorrelationId => "correlationId",
            Self::CausationId => "causationId",
            Self::PromptClass => "promptClass",
            Self::PromptContractId => "promptContractId",
            Self::PromptContractVersion => "promptContractVersion",
            Self::ContextId => "contextId",
            Self::ContextIntegrityHash => "contextIntegrityHash",
            Self::ProviderAdapterVersion => "providerAdapterVersion",
            Self::PrivacyClassification => "privacyClassification",
            Self::ProviderContextEnvelopeRef => "providerContextEnvelopeRef",
            Self::LocalRetentionClass => "localRetentionClass",
        }
    }
}

impl std::fmt::Display for ProvenanceLineageGap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "missing provenance lineage: {}", self.field_name())
    }
}

/// Lineage values that only the owner of the durable provenance record (the
/// supervisor's execution ledger) holds.
///
/// Every field is optional. An absent value becomes a typed
/// [`ProvenanceLineageGap`] when the schema requires it; it is never replaced by
/// a default or a placeholder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProvenanceLineage {
    /// The owning session.
    pub session_id: Option<String>,
    /// The correlation identity of the originating command.
    pub correlation_id: Option<String>,
    /// The causation identity of the originating event.
    pub causation_id: Option<String>,
    /// The class of prompt that produced the request.
    pub prompt_class: Option<PromptClass>,
    /// The governing prompt contract.
    pub prompt_contract_id: Option<String>,
    /// The governing prompt contract version.
    pub prompt_contract_version: Option<String>,
    /// The `ContextPackage` identity.
    pub context_id: Option<String>,
    /// The `ContextPackage` integrity hash.
    pub context_integrity_hash: Option<String>,
    /// The adapter version.
    pub provider_adapter_version: Option<String>,
    /// The privacy classification, when the request carries no label.
    pub privacy_classification: Option<String>,
    /// The provider-context envelope that governed transmission.
    pub provider_context_envelope_ref: Option<String>,
    /// The local retention class.
    pub local_retention_class: Option<LocalRetentionClass>,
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
    /// The goal revision the request was built under.
    pub goal_revision: Option<String>,
    /// The plan revision the request was built under.
    pub plan_revision: Option<String>,
    /// The project revision the request was built under.
    pub project_revision: Option<String>,
    /// The evidence revision the request was built under.
    pub evidence_revision: Option<String>,
}

/// The provenance fields the provider layer can source for one logical
/// request, plus the identity an attempt links to.
///
/// The projection is the provider layer's contribution to the TA §24.4 record.
/// It carries real identities, hashes, and timestamps only. Call
/// [`ProvenanceProjection::into_record`] with the owner-supplied lineage to
/// materialize the canonical record; if any required lineage is still missing
/// it returns a typed [`ProvenanceGapReport`] instead.
#[derive(Debug, Clone, PartialEq)]
pub struct ProvenanceProjection {
    provenance_id: String,
    logical_request_id: String,
    task_id: String,
    worker_id: String,
    session_id: Option<String>,
    conversation_id: Option<String>,
    correlation_id: Option<String>,
    provider_profile_id: String,
    model_id: String,
    provider_adapter_id: &'static str,
    provider_neutral_request_hash: String,
    retry_equivalence_fingerprint: String,
    request_settings_hash: String,
    tool_schema_hash: Option<String>,
    structured_output_schema_hash: Option<String>,
    privacy_classification: Option<String>,
    attempt_id: String,
    created_at: String,
    updated_at: String,
}

impl ProvenanceProjection {
    /// Derive the provider-layer fields for a request against a profile.
    ///
    /// `started_at` and `updated_at` are epoch seconds, the same clock the
    /// attempt record uses; they become the record's RFC 3339 timestamps.
    pub fn derive(
        profile: &ProviderProfile,
        request: &ModelRequest,
        attempt_id: &str,
        started_at: u64,
        updated_at: u64,
    ) -> Self {
        let model_id = if request.model_id.is_empty() {
            profile.model_id.clone()
        } else {
            request.model_id.clone()
        };
        Self {
            provenance_id: provenance_identity(request),
            logical_request_id: request.request_id.clone(),
            task_id: request.task_id.clone(),
            worker_id: request.worker_id.clone(),
            session_id: request.session_id.clone(),
            conversation_id: request.conversation_id.clone(),
            correlation_id: request.trace_id.clone(),
            provider_profile_id: profile.provider_profile_id.clone(),
            model_id,
            provider_adapter_id: adapter_id(profile.protocol),
            provider_neutral_request_hash: content_hash(&provider_neutral_material(request)),
            retry_equivalence_fingerprint: request_fingerprint(request),
            request_settings_hash: content_hash(&request_settings_material(profile)),
            tool_schema_hash: (!request.tools.is_empty())
                .then(|| content_hash(&serde_json::to_string(&request.tools).unwrap_or_default())),
            structured_output_schema_hash: request
                .response_schema_optional
                .as_ref()
                .map(|schema| content_hash(&schema.to_string())),
            privacy_classification: (!request.privacy_labels.is_empty())
                .then(|| request.privacy_labels.join(",")),
            attempt_id: attempt_id.to_string(),
            created_at: rfc3339_from_epoch_seconds(started_at),
            updated_at: rfc3339_from_epoch_seconds(updated_at),
        }
    }

    /// The identity of the provenance record. Every attempt under this logical
    /// request carries it as `provenanceId`.
    pub fn provenance_id(&self) -> &str {
        &self.provenance_id
    }

    /// The required lineage fields with no source, assuming no owner-supplied
    /// lineage.
    pub fn gaps(&self) -> Vec<ProvenanceLineageGap> {
        self.gaps_for(&ProvenanceLineage::default())
    }

    /// The required lineage fields still missing after merging the
    /// owner-supplied lineage, in canonical schema order.
    pub fn gaps_for(&self, lineage: &ProvenanceLineage) -> Vec<ProvenanceLineageGap> {
        let mut gaps = Vec::new();
        if self.session_id.is_none() && lineage.session_id.is_none() {
            gaps.push(ProvenanceLineageGap::SessionId);
        }
        if self.correlation_id.is_none() && lineage.correlation_id.is_none() {
            gaps.push(ProvenanceLineageGap::CorrelationId);
        }
        if lineage.causation_id.is_none() {
            gaps.push(ProvenanceLineageGap::CausationId);
        }
        if lineage.prompt_class.is_none() {
            gaps.push(ProvenanceLineageGap::PromptClass);
        }
        if lineage.prompt_contract_id.is_none() {
            gaps.push(ProvenanceLineageGap::PromptContractId);
        }
        if lineage.prompt_contract_version.is_none() {
            gaps.push(ProvenanceLineageGap::PromptContractVersion);
        }
        if lineage.context_id.is_none() {
            gaps.push(ProvenanceLineageGap::ContextId);
        }
        if lineage.context_integrity_hash.is_none() {
            gaps.push(ProvenanceLineageGap::ContextIntegrityHash);
        }
        if lineage.provider_adapter_version.is_none() {
            gaps.push(ProvenanceLineageGap::ProviderAdapterVersion);
        }
        if self.privacy_classification.is_none() && lineage.privacy_classification.is_none() {
            gaps.push(ProvenanceLineageGap::PrivacyClassification);
        }
        if lineage.provider_context_envelope_ref.is_none() {
            gaps.push(ProvenanceLineageGap::ProviderContextEnvelopeRef);
        }
        if lineage.local_retention_class.is_none() {
            gaps.push(ProvenanceLineageGap::LocalRetentionClass);
        }
        gaps
    }

    /// Materialize the canonical `ProviderRequestProvenance` record.
    ///
    /// Returns the typed gap report, and no record at all, when any required
    /// lineage field still has no source. A record is never returned with a
    /// placeholder identity, hash, or classification.
    pub fn into_record(
        &self,
        lineage: ProvenanceLineage,
    ) -> Result<ProviderRequestProvenance, ProvenanceGapReport> {
        let gaps = self.gaps_for(&lineage);
        if !gaps.is_empty() {
            return Err(ProvenanceGapReport {
                provenance_id: self.provenance_id.clone(),
                gaps,
            });
        }
        let session_id = self
            .session_id
            .clone()
            .or(lineage.session_id)
            .expect("gap check proved sessionId present");
        let correlation_id = self
            .correlation_id
            .clone()
            .or(lineage.correlation_id)
            .expect("gap check proved correlationId present");
        let causation_id = lineage
            .causation_id
            .expect("gap check proved causationId present");
        let prompt_class = lineage
            .prompt_class
            .expect("gap check proved promptClass present");
        let prompt_contract_id = lineage
            .prompt_contract_id
            .expect("gap check proved promptContractId present");
        let prompt_contract_version = lineage
            .prompt_contract_version
            .expect("gap check proved promptContractVersion present");
        let context_id = lineage
            .context_id
            .expect("gap check proved contextId present");
        let context_integrity_hash = lineage
            .context_integrity_hash
            .expect("gap check proved contextIntegrityHash present");
        let provider_adapter_version = lineage
            .provider_adapter_version
            .expect("gap check proved providerAdapterVersion present");
        let privacy_classification = self
            .privacy_classification
            .clone()
            .or(lineage.privacy_classification)
            .expect("gap check proved privacyClassification present");
        let provider_context_envelope_ref = lineage
            .provider_context_envelope_ref
            .expect("gap check proved providerContextEnvelopeRef present");
        let local_retention_class = lineage
            .local_retention_class
            .expect("gap check proved localRetentionClass present");
        Ok(ProviderRequestProvenance {
            provenance_id: self.provenance_id.clone(),
            logical_request_id: self.logical_request_id.clone(),
            task_id: self.task_id.clone(),
            worker_id: self.worker_id.clone(),
            session_id,
            conversation_id: self.conversation_id.clone(),
            correlation_id,
            causation_id,
            prompt_class,
            prompt_contract_id,
            prompt_contract_version,
            runtime_instruction_artifact_id: lineage.runtime_instruction_artifact_id,
            runtime_instruction_artifact_hash: lineage.runtime_instruction_artifact_hash,
            template_id: lineage.template_id,
            template_version: lineage.template_version,
            template_hash: lineage.template_hash,
            context_id,
            context_integrity_hash,
            goal_revision: lineage.goal_revision,
            plan_revision: lineage.plan_revision,
            project_revision: lineage.project_revision,
            evidence_revision: lineage.evidence_revision,
            provider_profile_id: self.provider_profile_id.clone(),
            model_id: self.model_id.clone(),
            provider_adapter_id: self.provider_adapter_id.to_string(),
            provider_adapter_version,
            provider_neutral_request_hash: self.provider_neutral_request_hash.clone(),
            retry_equivalence_fingerprint: self.retry_equivalence_fingerprint.clone(),
            request_settings_hash: self.request_settings_hash.clone(),
            tool_schema_hash: self.tool_schema_hash.clone(),
            structured_output_schema_hash: self.structured_output_schema_hash.clone(),
            privacy_classification,
            provider_context_envelope_ref,
            local_retention_class,
            // A newly materialized record is live and has no known deletion
            // blocker; the owner updates both as retention state changes.
            deletion_status: DeletionStatus::Active,
            retention_dependency_refs: Vec::new(),
            // A profile change invalidates the request identity.
            invalidation_dependency_refs: vec![self.provider_profile_id.clone()],
            attempt_ids: vec![self.attempt_id.clone()],
            // No response event, proposal, or validation evidence has been
            // produced at construction time.
            normalized_response_event_refs: Vec::new(),
            proposal_refs: Vec::new(),
            validation_evidence_refs: Vec::new(),
            schema_version: PROVENANCE_SCHEMA_VERSION.to_string(),
            created_at: self.created_at.clone(),
            updated_at: self.updated_at.clone(),
        })
    }
}

/// A typed report of required provenance lineage the provider layer could not
/// source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvenanceGapReport {
    /// The record identity the gaps belong to.
    pub provenance_id: String,
    /// The missing required fields, in canonical schema order.
    pub gaps: Vec<ProvenanceLineageGap>,
}

impl std::fmt::Display for ProvenanceGapReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "provenance {} is incomplete: {}",
            self.provenance_id,
            self.gaps
                .iter()
                .map(|gap| gap.field_name())
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

impl std::error::Error for ProvenanceGapReport {}

/// The adapter identity that serves a protocol (TA §57.8.1).
pub const fn adapter_id(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::ChatCompletions => "chat-completions",
        Protocol::Responses => "responses",
        Protocol::Messages => "messages",
        Protocol::Custom => "custom",
    }
}

/// The provider-neutral request material, excluding the lineage identities that
/// make a request distinct rather than a request different.
fn provider_neutral_material(request: &ModelRequest) -> String {
    serde_json::json!({
        "modelId": request.model_id,
        "systemInstructions": request.system_instructions,
        "messages": request.messages_or_input_items,
        "tools": request.tools,
        "responseSchema": request.response_schema_optional,
        "modalities": request.modalities,
        "maximumContextLimit": request.maximum_context_limit,
    })
    .to_string()
}

/// The effective request settings, as the values that reach the provider.
fn request_settings_material(profile: &ProviderProfile) -> String {
    serde_json::json!({
        "temperatureBits": profile.request_settings.temperature.to_bits(),
        "maxTokens": profile.request_settings.max_tokens,
        "timeoutSeconds": profile.request_settings.timeout_seconds,
    })
    .to_string()
}

/// Format epoch seconds as an RFC 3339 UTC timestamp.
pub(crate) fn rfc3339_from_epoch_seconds(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let remainder = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = remainder / 3_600;
    let minute = (remainder % 3_600) / 60;
    let second = remainder % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Howard Hinnant's `civil_from_days`: days since 1970-01-01 to a civil date.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::{ProvenanceLineageGap, rfc3339_from_epoch_seconds};

    #[test]
    fn epoch_seconds_format_as_rfc3339_utc() {
        assert_eq!(rfc3339_from_epoch_seconds(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_from_epoch_seconds(1), "1970-01-01T00:00:01Z");
        assert_eq!(
            rfc3339_from_epoch_seconds(951_782_400),
            "2000-02-29T00:00:00Z",
            "leap day"
        );
        assert_eq!(
            rfc3339_from_epoch_seconds(1_767_225_600),
            "2026-01-01T00:00:00Z"
        );
    }

    #[test]
    fn every_gap_names_a_distinct_canonical_field() {
        let mut names: Vec<&str> = ProvenanceLineageGap::ALL
            .iter()
            .map(|gap| gap.field_name())
            .collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count, "gap field names are distinct");
        assert!(names.iter().all(|name| !name.is_empty()));
    }
}
