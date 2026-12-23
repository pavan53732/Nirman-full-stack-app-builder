//! The `settings.update_provider` command: validate a `ProviderProfile`,
//! place its credential in the operating-system keychain, and persist the
//! profile (AGENTS.md §12; BS §11.2; ADR-208).
//!
//! The profile carries only a `keyring:` credential *reference*. When the
//! payload also supplies the raw key (`apiKey`), the command writes the secret
//! to the credential store under that reference and never puts it in the
//! profile, the ledger, the durable event, or the response. When no key is
//! supplied the referenced credential must already exist, so a stored profile
//! never points at a missing secret.
//!
//! The profile is persisted only after it validates and the credential step
//! succeeds; a rejected update writes nothing.

use std::fmt;

use nirman_control_plane::{Ledger, LedgerError};
use nirman_domain::provider::ProviderProfile;
use nirman_ipc::UICommandEnvelope;
use nirman_provider::credential::{CredentialError, CredentialStore, Secret, keyring_name};
use serde_json::{Value, json};

/// A failure of `settings.update_provider`, before it becomes a typed UI error.
#[derive(Debug)]
pub enum SettingsError {
    /// The profile or payload is malformed or violates the profile contract.
    Invalid {
        /// The stable code for logs and typed errors.
        code: &'static str,
        /// A safe message that names no secret.
        message: String,
    },
    /// The credential store refused the operation.
    Credential(String),
    /// The ledger rejected the profile or the durable event.
    Ledger(LedgerError),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid { code, message } => write!(formatter, "{code}: {message}"),
            Self::Credential(message) => write!(formatter, "credential store failed: {message}"),
            Self::Ledger(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for SettingsError {}

impl From<LedgerError> for SettingsError {
    fn from(value: LedgerError) -> Self {
        Self::Ledger(value)
    }
}

fn invalid(code: &'static str, message: impl Into<String>) -> SettingsError {
    SettingsError::Invalid {
        code,
        message: message.into(),
    }
}

/// The deterministic reference for a profile that supplied none.
fn default_reference(profile_id: &str) -> String {
    format!("keyring:provider/{profile_id}")
}

/// Parse the profile, resolve its credential reference, and validate it.
///
/// The returned profile carries the resolved reference. It never carries a
/// raw key: a profile whose reference looks like one is rejected by
/// [`ProviderProfile::validate`].
fn validated_profile(payload: &Value) -> Result<ProviderProfile, SettingsError> {
    let profile_value = payload
        .get("profile")
        .ok_or_else(|| invalid("PROFILE_REQUIRED", "'profile' is required"))?;
    // The serde message can quote the offending value, so only the position is
    // reported: a malformed field must not echo a secret into an error.
    let mut profile: ProviderProfile =
        serde_json::from_value(profile_value.clone()).map_err(|error| {
            invalid(
                "PROFILE_MALFORMED",
                format!(
                    "provider profile is malformed at line {} column {}",
                    error.line(),
                    error.column()
                ),
            )
        })?;

    if profile.provider_profile_id.trim().is_empty() {
        return Err(invalid(
            "PROFILE_MISSING_ID",
            "providerProfileId must not be empty",
        ));
    }
    if profile.api_key_secret_ref.trim().is_empty() {
        profile.api_key_secret_ref = default_reference(&profile.provider_profile_id);
    }
    keyring_name(&profile.api_key_secret_ref).map_err(|_| {
        invalid(
            "PROFILE_CREDENTIAL_REFERENCE",
            "apiKeySecretRef must be a keyring:<name> reference",
        )
    })?;
    for reference in &profile.custom_headers_secret_refs {
        if reference.trim().is_empty() {
            continue;
        }
        keyring_name(reference).map_err(|_| {
            invalid(
                "PROFILE_CREDENTIAL_REFERENCE",
                "every custom header secret reference must be a keyring:<name> reference",
            )
        })?;
    }
    profile.validate().map_err(|defect| {
        invalid(
            defect.code(),
            format!("provider profile rejected: {defect}"),
        )
    })?;
    Ok(profile)
}

/// Put the supplied key in the credential store, or confirm the referenced one
/// exists. Returns whether a secret was written by this call.
fn ensure_credential(
    store: &dyn CredentialStore,
    profile: &ProviderProfile,
    payload: &Value,
) -> Result<bool, SettingsError> {
    let reference = profile.api_key_secret_ref.as_str();
    let supplied = payload
        .get("apiKey")
        .and_then(Value::as_str)
        .filter(|key| !key.trim().is_empty());
    match supplied {
        Some(key) => {
            store
                .put(reference, &Secret::new(key))
                .map_err(|error| match error {
                    CredentialError::InvalidReference(shown) => invalid(
                        "PROFILE_CREDENTIAL_REFERENCE",
                        format!("invalid reference {shown}"),
                    ),
                    other => SettingsError::Credential(other.to_string()),
                })?;
            Ok(true)
        }
        None => match store.get(reference) {
            Ok(_) => Ok(false),
            // BS §76.2: the reference is a sensitive field of this command, so
            // the safe message names the profile's credential binding rather
            // than echoing the reference the caller sent.
            Err(CredentialError::NotFound) => Err(invalid(
                "PROFILE_CREDENTIAL_MISSING",
                "no credential is stored for this profile's credential reference;                  supply apiKey to store one"
                    .to_owned(),
            )),
            Err(error) => Err(SettingsError::Credential(error.to_string())),
        },
    }
}

/// Serve `settings.update_provider`.
///
/// # Errors
///
/// Returns a typed error for a malformed or invalid profile, a credential-store
/// refusal, or a ledger failure. Nothing is persisted on any error path.
pub fn execute(
    ledger: &Ledger,
    store: &dyn CredentialStore,
    envelope: &UICommandEnvelope,
) -> Result<Value, SettingsError> {
    let profile = validated_profile(&envelope.payload)?;
    let credential_stored = ensure_credential(store, &profile, &envelope.payload)?;

    ledger.save_provider_profile(&profile)?;
    // BS §76.2: the registry marks `credentialReference` sensitive for this
    // command, so the durable event names the profile and reports that a
    // credential is bound without copying the reference itself. The event goes
    // through the registry-driven redaction, so a field the registry marks
    // sensitive can never be recorded by accident.
    let event = json!({
        "providerProfileId": profile.provider_profile_id,
        "credentialReference": profile.api_key_secret_ref,
        "credentialStored": credential_stored,
        "enabled": profile.enabled,
        "status": profile.status,
        "updatedAt": profile.updated_at,
    });
    let hidden = crate::redaction::hidden_fields("settings.update_provider");
    ledger.record_event(
        &envelope.project_scope,
        "settings.provider.updated",
        None,
        crate::redaction::redact_payload(&event, &hidden),
    )?;

    // Only references and profile metadata leave the command; the secret
    // stays in the credential store.
    Ok(json!({
        "profile": profile,
        "credentialReference": profile.api_key_secret_ref,
        "credentialStored": credential_stored,
        "secretMaterialReturned": false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_ipc::SCHEMA_VERSION;
    use nirman_provider::credential::MemoryCredentialStore;

    fn ledger() -> Ledger {
        Ledger::open_in_memory().expect("in-memory ledger")
    }

    fn envelope(payload: Value) -> UICommandEnvelope {
        UICommandEnvelope {
            schema_version: SCHEMA_VERSION,
            installation_id: "install".into(),
            user_scope: "user".into(),
            project_scope: "project".into(),
            command_kind: "settings.update_provider".into(),
            payload,
            expected_projection_revision: 0,
            idempotency_key: Some("settings-key".into()),
            correlation_id: "corr-settings".into(),
            causation_id: None,
            sensitive_field_policy: "default".into(),
        }
    }

    fn profile_json() -> Value {
        json!({
            "providerProfileId": "provider-1",
            "displayName": "Example provider",
            "compatibilityMode": "openai_compatible",
            "protocol": "chat_completions",
            "baseUrl": "https://api.example.com/v1",
            "apiKeySecretRef": "",
            "customHeadersSecretRefs": [],
            "modelId": "model-1",
            "visionModelId": null,
            "reasoningModelId": null,
            "organizationId": null,
            "projectId": null,
            "capabilities": ["text"],
            "capabilityOverrides": [],
            "attentionCapabilities": {
                "profileId": "attention-profile-1",
                "providerProfileId": "provider-1",
                "modelId": "model-1",
                "source": "UNPROFILED",
                "declaredContextTokens": 128000,
                "reliableLiteralSpanTokens": null,
                "reliableGistSpanTokens": null,
                "positionalRecall": [],
                "multiNeedleRecall": null,
                "distractorSensitivity": "UNKNOWN",
                "postCompactionRetention": null,
                "toolResultRecallDecay": null,
                "supportsPrefixCaching": false,
                "supportsStructuredCache": false,
                "lastProbedAt": null,
                "probeFixtureId": null,
                "evidenceIds": [],
                "confidence": "LOW"
            },
            "reasoningCapabilityProfile": {
                "supportsNativeReasoning": "unknown",
                "supportedEffortLevels": [],
                "maxReasoningTokens": null,
                "reasoningUsage": "unavailable",
                "effortParameterMapping": [],
                "supportsPerRequestEffortChange": false,
                "supportsContinuation": "unknown"
            },
            "defaultReasoningEffort": "normal",
            "requestSettings": {
                "temperature": 0.7,
                "maxTokens": null,
                "timeoutSeconds": 120,
                "retryPolicy": null
            },
            "privacyPolicy": null,
            "networkPolicy": null,
            "enabled": true,
            "status": "configured",
            "lastConnectionTest": null,
            "createdAt": "2026-01-01T00:00:00Z",
            "updatedAt": "2026-01-01T00:00:00Z",
            "providerCircuitState": "CLOSED"
        })
    }

    #[test]
    fn a_valid_profile_stores_only_the_reference_and_the_secret_in_the_store() {
        let ledger = ledger();
        let store = MemoryCredentialStore::new();
        let raw_key = "sk-test-secret-value-123456";

        let value = execute(
            &ledger,
            &store,
            &envelope(json!({ "profile": profile_json(), "apiKey": raw_key })),
        )
        .expect("update");

        assert_eq!(value["credentialReference"], "keyring:provider/provider-1");
        assert_eq!(value["credentialStored"], true);
        assert_eq!(value["secretMaterialReturned"], false);
        assert_eq!(
            store
                .get("keyring:provider/provider-1")
                .expect("stored")
                .expose(),
            raw_key
        );
        // The raw key is nowhere in the response or the durable event.
        assert!(!value.to_string().contains(raw_key));
        let events = ledger.events_after("project", 0).expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "settings.provider.updated");
        let event = events[0].payload.to_string();
        assert!(!event.contains(raw_key));
        // BS §76.2: the reference is a sensitive field for this command, so the
        // durable event does not carry it either.
        assert!(!event.contains("keyring:provider/provider-1"), "{event}");
        assert_eq!(
            events[0].payload["credentialReference"],
            crate::redaction::REDACTED
        );

        let saved = ledger
            .provider_profile("provider-1")
            .expect("read")
            .expect("saved");
        assert_eq!(saved.api_key_secret_ref, "keyring:provider/provider-1");
    }

    #[test]
    fn an_existing_credential_is_reused_without_resending_the_key() {
        let ledger = ledger();
        let store = MemoryCredentialStore::new();
        store
            .put(
                "keyring:provider/provider-1",
                &Secret::new("already-stored-key"),
            )
            .expect("pre-store");

        let value = execute(
            &ledger,
            &store,
            &envelope(json!({ "profile": profile_json() })),
        )
        .expect("update");

        assert_eq!(value["credentialStored"], false);
        assert!(
            ledger
                .provider_profile("provider-1")
                .expect("read")
                .is_some()
        );
    }

    #[test]
    fn a_missing_credential_blocks_the_update_and_persists_nothing() {
        let ledger = ledger();
        let store = MemoryCredentialStore::new();

        let error = execute(
            &ledger,
            &store,
            &envelope(json!({ "profile": profile_json() })),
        )
        .expect_err("rejected");

        assert!(matches!(
            error,
            SettingsError::Invalid {
                code: "PROFILE_CREDENTIAL_MISSING",
                ..
            }
        ));
        assert!(
            ledger
                .provider_profile("provider-1")
                .expect("read")
                .is_none()
        );
        assert!(
            ledger
                .events_after("project", 0)
                .expect("events")
                .is_empty()
        );
    }

    #[test]
    fn a_raw_key_in_the_profile_reference_is_rejected_before_storing() {
        let ledger = ledger();
        let store = MemoryCredentialStore::new();
        let mut profile = profile_json();
        profile["apiKeySecretRef"] = json!("sk-raw-key-should-never-be-stored");

        let error = execute(
            &ledger,
            &store,
            &envelope(json!({ "profile": profile, "apiKey": "sk-other" })),
        )
        .expect_err("rejected");

        assert!(matches!(
            error,
            SettingsError::Invalid {
                code: "PROFILE_CREDENTIAL_REFERENCE" | "PROFILE_RAW_CREDENTIAL",
                ..
            }
        ));
        assert!(
            ledger
                .provider_profile("provider-1")
                .expect("read")
                .is_none()
        );
    }

    #[test]
    fn an_invalid_profile_is_rejected_and_nothing_is_persisted() {
        let ledger = ledger();
        let store = MemoryCredentialStore::new();
        let mut profile = profile_json();
        profile["baseUrl"] = json!("http://localhost:8080");

        let error = execute(
            &ledger,
            &store,
            &envelope(json!({ "profile": profile, "apiKey": "sk-test" })),
        )
        .expect_err("rejected");

        assert!(matches!(
            error,
            SettingsError::Invalid {
                code: "PROFILE_NON_PUBLIC_HOST" | "PROFILE_PLAINTEXT_TRANSPORT",
                ..
            }
        ));
        assert!(
            ledger
                .provider_profile("provider-1")
                .expect("read")
                .is_none()
        );
        assert!(
            ledger
                .events_after("project", 0)
                .expect("events")
                .is_empty()
        );
    }

    #[test]
    fn a_malformed_profile_never_echoes_its_value() {
        let ledger = ledger();
        let store = MemoryCredentialStore::new();
        let mut profile = profile_json();
        profile["modelId"] = json!(["sk-should-not-appear"]);

        let error = execute(&ledger, &store, &envelope(json!({ "profile": profile })))
            .expect_err("rejected");

        let shown = error.to_string();
        assert!(shown.contains("PROFILE_MALFORMED"), "{shown}");
        assert!(!shown.contains("sk-should-not-appear"), "{shown}");
    }

    #[test]
    fn a_profile_without_an_identity_is_rejected() {
        let ledger = ledger();
        let store = MemoryCredentialStore::new();
        let mut profile = profile_json();
        profile["providerProfileId"] = json!("");

        let error = execute(
            &ledger,
            &store,
            &envelope(json!({ "profile": profile, "apiKey": "sk-test" })),
        )
        .expect_err("rejected");

        assert!(matches!(
            error,
            SettingsError::Invalid {
                code: "PROFILE_MISSING_ID",
                ..
            }
        ));
    }
}
