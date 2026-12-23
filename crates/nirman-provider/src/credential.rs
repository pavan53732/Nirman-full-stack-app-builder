//! Credential references and the operating-system keychain (AGENTS.md §12;
//! BS §11.2).
//!
//! A `ProviderProfile` stores only `apiKeySecretRef`. The secret is written to
//! the Windows Credential Manager through the `keyring` crate and is read only
//! at the moment a request is issued. Nothing in this module can serialise a
//! secret into a profile, event, task summary, or log line.

use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

/// The service name under which Nirman stores provider credentials.
pub const KEYRING_SERVICE: &str = "nirman.provider";

/// The scheme every credential reference must carry.
pub const REFERENCE_SCHEME: &str = "keyring:";

/// A credential-store failure.
#[derive(Debug)]
pub enum CredentialError {
    /// No value is stored for the reference.
    NotFound,
    /// The operating-system store refused the operation.
    Backend(String),
    /// The reference is not a keychain reference. The value is deliberately
    /// not the offending reference: a malformed reference field may hold a
    /// pasted credential, and this error reaches the UI and logs.
    InvalidReference(String),
}

impl fmt::Display for CredentialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("credential not found"),
            Self::Backend(detail) => write!(f, "credential backend failed: {detail}"),
            Self::InvalidReference(reason) => {
                write!(f, "invalid credential reference: {reason}")
            }
        }
    }
}

/// The error for a reference that is not a `keyring:<name>` reference.
///
/// It names the expected shape and never echoes the supplied value, because a
/// malformed reference field may hold a pasted credential.
fn invalid_reference() -> CredentialError {
    CredentialError::InvalidReference(format!("expected {REFERENCE_SCHEME}<name>"))
}

/// Splits a `keyring:<name>` reference into its store name.
pub fn keyring_name(reference: &str) -> Result<&str, CredentialError> {
    let name = reference
        .strip_prefix(REFERENCE_SCHEME)
        .ok_or_else(invalid_reference)?;
    if name.trim().is_empty() {
        return Err(invalid_reference());
    }
    Ok(name)
}

/// A secret whose `Debug` output is redacted.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    /// Wrap a secret value.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Borrow the value. Callers must not log or persist it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([REDACTED])")
    }
}

/// The credential store contract.
pub trait CredentialStore: Send + Sync {
    /// Store a secret under a `keyring:` reference.
    fn put(&self, reference: &str, secret: &Secret) -> Result<(), CredentialError>;
    /// Read the secret for a `keyring:` reference.
    fn get(&self, reference: &str) -> Result<Secret, CredentialError>;
    /// Remove the secret for a `keyring:` reference.
    fn delete(&self, reference: &str) -> Result<(), CredentialError>;
}

/// An in-memory store, for tests and for a session whose keychain is absent.
#[derive(Default)]
pub struct MemoryCredentialStore {
    entries: Mutex<HashMap<String, String>>,
}

impl MemoryCredentialStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }
}

impl CredentialStore for MemoryCredentialStore {
    fn put(&self, reference: &str, secret: &Secret) -> Result<(), CredentialError> {
        keyring_name(reference)?;
        self.entries
            .lock()
            .expect("credential mutex")
            .insert(reference.to_string(), secret.expose().to_string());
        Ok(())
    }

    fn get(&self, reference: &str) -> Result<Secret, CredentialError> {
        keyring_name(reference)?;
        self.entries
            .lock()
            .expect("credential mutex")
            .get(reference)
            .map(|value| Secret::new(value.clone()))
            .ok_or(CredentialError::NotFound)
    }

    fn delete(&self, reference: &str) -> Result<(), CredentialError> {
        keyring_name(reference)?;
        self.entries
            .lock()
            .expect("credential mutex")
            .remove(reference)
            .map(|_| ())
            .ok_or(CredentialError::NotFound)
    }
}

/// The Windows credential-manager store.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsCredentialStore;

impl OsCredentialStore {
    /// A store bound to the current user's credential manager.
    pub fn new() -> Self {
        Self
    }

    fn entry(reference: &str) -> Result<keyring::Entry, CredentialError> {
        let name = keyring_name(reference)?;
        keyring::Entry::new(KEYRING_SERVICE, name)
            .map_err(|error| CredentialError::Backend(error.to_string()))
    }
}

impl CredentialStore for OsCredentialStore {
    fn put(&self, reference: &str, secret: &Secret) -> Result<(), CredentialError> {
        Self::entry(reference)?
            .set_password(secret.expose())
            .map_err(|error| CredentialError::Backend(error.to_string()))
    }

    fn get(&self, reference: &str) -> Result<Secret, CredentialError> {
        match Self::entry(reference)?.get_password() {
            Ok(value) => Ok(Secret::new(value)),
            Err(keyring::Error::NoEntry) => Err(CredentialError::NotFound),
            Err(error) => Err(CredentialError::Backend(error.to_string())),
        }
    }

    fn delete(&self, reference: &str) -> Result<(), CredentialError> {
        match Self::entry(reference)?.delete_credential() {
            Ok(()) => Ok(()),
            Err(keyring::Error::NoEntry) => Err(CredentialError::NotFound),
            Err(error) => Err(CredentialError::Backend(error.to_string())),
        }
    }
}

/// Header and field names whose values are masked whatever they contain.
///
/// TA §48.2 requires the provider bridge to strip secrets from logs; matching
/// by name as well as by known value means a credential that was never seen by
/// the redactor still cannot be logged.
pub const SENSITIVE_FIELD_NAMES: [&str; 12] = [
    "authorization",
    "proxy-authorization",
    "x-api-key",
    "api-key",
    "api_key",
    "apikey",
    "x-auth-token",
    "access_token",
    "refresh_token",
    "password",
    "cookie",
    "set-cookie",
];

/// Whether a header or JSON field name carries credential material.
pub fn is_sensitive_field(name: &str) -> bool {
    let lowered = name.to_ascii_lowercase();
    SENSITIVE_FIELD_NAMES.contains(&lowered.as_str())
}

/// Redact a header list for logging: a sensitive header's value is replaced
/// entirely, and every other value is scrubbed of known secrets.
pub fn redact_headers(headers: &[(String, String)], secrets: &[&str]) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(name, value)| {
            if is_sensitive_field(name) {
                (name.clone(), "[REDACTED]".to_string())
            } else {
                (name.clone(), redact(value, secrets))
            }
        })
        .collect()
}

/// Redact one JSON payload for logging or diagnostics.
///
/// Sensitive field values are replaced wholesale, strings are scrubbed of every
/// known secret, and arrays and objects are walked recursively. The shape is
/// preserved so a diagnostic stays readable.
pub fn redact_json(value: &serde_json::Value, secrets: &[&str]) -> serde_json::Value {
    match value {
        serde_json::Value::String(text) => serde_json::Value::String(redact(text, secrets)),
        serde_json::Value::Array(items) => serde_json::Value::Array(
            items
                .iter()
                .map(|item| redact_json(item, secrets))
                .collect(),
        ),
        serde_json::Value::Object(object) => serde_json::Value::Object(
            object
                .iter()
                .map(|(name, value)| {
                    if is_sensitive_field(name) && !value.is_null() {
                        (name.clone(), serde_json::json!("[REDACTED]"))
                    } else {
                        (name.clone(), redact_json(value, secrets))
                    }
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Replaces every occurrence of each secret in `text` with `[REDACTED]`.
///
/// Every provider failure detail and every log line that could carry a provider
/// response passes through this function, so a provider that echoes a key back
/// cannot put it into a durable record.
pub fn redact(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_string();
    for secret in secrets {
        if !secret.is_empty() {
            out = out.replace(secret, "[REDACTED]");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_never_prints_its_value() {
        let secret = Secret::new("sk-do-not-print");
        assert_eq!(format!("{secret:?}"), "Secret([REDACTED])");
    }

    #[test]
    fn the_memory_store_round_trips_and_forgets() {
        let store = MemoryCredentialStore::new();
        let reference = "keyring:provider/p1";
        assert!(matches!(
            store.get(reference),
            Err(CredentialError::NotFound)
        ));
        store
            .put(reference, &Secret::new("value-12345678"))
            .unwrap();
        assert_eq!(store.get(reference).unwrap().expose(), "value-12345678");
        store.delete(reference).unwrap();
        assert!(matches!(
            store.get(reference),
            Err(CredentialError::NotFound)
        ));
    }

    #[test]
    fn a_non_keychain_reference_is_refused() {
        let store = MemoryCredentialStore::new();
        assert!(matches!(
            store.put("sk-raw", &Secret::new("x")),
            Err(CredentialError::InvalidReference(_))
        ));
    }

    #[test]
    fn a_malformed_reference_is_never_echoed() {
        let store = MemoryCredentialStore::new();
        let pasted = "a-pasted-credential-value";
        let error = store
            .put(pasted, &Secret::new("x"))
            .expect_err("not a keychain reference");
        let shown = error.to_string();
        assert!(
            !shown.contains(pasted),
            "the offending value must not reach a log or the UI: {shown}"
        );
        assert!(shown.contains("keyring:"), "{shown}");
    }

    #[test]
    fn redaction_removes_every_occurrence() {
        let text = "key sk-abcdefgh appeared twice: sk-abcdefgh";
        let redacted = redact(text, &["sk-abcdefgh"]);
        assert!(!redacted.contains("sk-abcdefgh"));
        assert_eq!(redacted.matches("[REDACTED]").count(), 2);
    }

    #[test]
    fn short_secrets_are_redacted_too() {
        let redacted = redact("token=abc and abc", &["abc"]);
        assert_eq!(redacted, "token=[REDACTED] and [REDACTED]");
        // An empty secret is not a secret and must not rewrite the text.
        assert_eq!(redact("unchanged", &[""]), "unchanged");
    }

    #[test]
    fn a_sensitive_header_is_masked_by_name_even_when_unseen() {
        let headers = vec![
            ("Authorization".to_string(), "Bearer sk-unseen".to_string()),
            ("content-type".to_string(), "application/json".to_string()),
        ];
        let redacted = redact_headers(&headers, &[]);
        assert_eq!(redacted[0].1, "[REDACTED]");
        assert_eq!(redacted[1].1, "application/json");
        assert!(is_sensitive_field("X-Api-Key"));
        assert!(!is_sensitive_field("content-type"));
    }

    #[test]
    fn json_redaction_masks_named_fields_and_known_values_recursively() {
        let value = serde_json::json!({
            "authorization": "Bearer abc",
            "model": "echo of abc",
            "nested": [{ "api_key": "def", "note": "fine" }],
            "empty": null,
        });
        let redacted = redact_json(&value, &["abc"]);
        assert_eq!(redacted["authorization"], "[REDACTED]");
        assert_eq!(redacted["model"], "echo of [REDACTED]");
        assert_eq!(redacted["nested"][0]["api_key"], "[REDACTED]");
        assert_eq!(redacted["nested"][0]["note"], "fine");
        assert!(redacted["empty"].is_null());
    }
}
