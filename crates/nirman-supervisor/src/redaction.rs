//! The §76.2 sensitive-field policy, applied to command payloads.
//!
//! Build spec §76.1 registers, for every admitted command kind, the exact
//! payload fields whose values follow the §76.2 sensitive-field policy; §76.2
//! states that such a value is "never copied into an event or error message".
//! The registry in `nirman-ipc` carries those names as
//! [`CommandSpec::sensitive_fields`](nirman_ipc::CommandSpec::sensitive_fields),
//! so this module is driven entirely by the registry: it has no field list of
//! its own.
//!
//! One refinement is needed for secret material. The registry marks a
//! *credential reference* sensitive, and the value that reference stands for —
//! the key or password a caller supplies beside it — is strictly more sensitive
//! than the reference. A command whose registry row declares
//! `credentialReference` therefore also hides the secret-material names in
//! [`SECRET_MATERIAL`], so a caller's key never reaches a fingerprint, an event,
//! a log line, or an error message.
//!
//! Everything here is a pure function of a payload, so it is total and
//! testable without a ledger, a pipe, or a process.

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// The payload field names that carry secret material rather than a reference
/// to it.
///
/// These are hidden only for a command whose registry row declares
/// `credentialReference` (build spec §76.1), so a command that never accepts a
/// credential is not given a redaction rule it does not need.
const SECRET_MATERIAL: [&str; 4] = ["apiKey", "apiKeySecret", "clientSecret", "password"];

/// The value written where a sensitive field was removed.
pub const REDACTED: &str = "<redacted>";

/// The payload fields a command kind hides, from its registry row.
///
/// The result is the registry's `sensitiveFields` — plus [`SECRET_MATERIAL`]
/// when that row declares `credentialReference`. An unregistered kind hides
/// nothing, because no row declares anything for it and the command is refused
/// before its payload is used.
#[must_use]
pub fn hidden_fields(kind: &str) -> Vec<&'static str> {
    let Some(spec) = nirman_ipc::resolve_command_kind(kind) else {
        return Vec::new();
    };
    let mut hidden: Vec<&'static str> = spec.sensitive_fields.to_vec();
    if hidden.contains(&"credentialReference") {
        hidden.extend(SECRET_MATERIAL);
    }
    hidden
}

/// Whether a payload key is one the policy hides.
///
/// The comparison is case-insensitive: the registry names the canonical
/// camelCase field, and a caller that spells it differently is still carrying
/// the same value.
fn is_hidden(key: &str, hidden: &[&str]) -> bool {
    hidden.iter().any(|field| field.eq_ignore_ascii_case(key))
}

/// The payload with every hidden field replaced by its SHA-256 digest.
///
/// Used for the idempotency request fingerprint, which is stored durably beside
/// the prior outcome: the digest still distinguishes two different values, and
/// the ledger holds no secret (AGENTS.md §12).
#[must_use]
pub fn fingerprint_payload(payload: &Value, hidden: &[&str]) -> Value {
    map_hidden(payload, hidden, |value| {
        Value::String(format!("sha256:{}", sha256_hex(value)))
    })
}

/// The payload with every hidden field replaced by [`REDACTED`].
///
/// Used wherever a payload value would otherwise be copied into a durable event
/// or a diagnostic.
#[must_use]
pub fn redact_payload(payload: &Value, hidden: &[&str]) -> Value {
    map_hidden(payload, hidden, |_| Value::String(REDACTED.to_owned()))
}

/// Every hidden value a payload carries, at any depth.
///
/// A value shorter than two characters is not collected: replacing a one- or
/// two-character token inside an unrelated message would corrupt the message
/// without protecting anything meaningful.
#[must_use]
pub fn hidden_values(payload: &Value, hidden: &[&str]) -> Vec<String> {
    let mut values = Vec::new();
    collect_hidden_values(payload, hidden, &mut values);
    values
}

/// `text` with every occurrence of a hidden payload value replaced by
/// [`REDACTED`].
///
/// The typed error message of a command is built from names and identifiers the
/// use case formats, and one of them can be a value the registry marks
/// sensitive (a credential reference, a destination path). This removes exactly
/// the values the caller supplied, so a diagnostic can never echo one.
#[must_use]
pub fn scrub_message(text: &str, payload: &Value, hidden: &[&str]) -> String {
    let values = hidden_values(payload, hidden);
    let mut text = text.to_owned();
    for value in values {
        if text.contains(&value) {
            text = text.replace(&value, REDACTED);
        }
    }
    text
}

/// Apply `replace` to every hidden field of `value`, at any depth.
fn map_hidden(value: &Value, hidden: &[&str], replace: impl Fn(&str) -> Value + Copy) -> Value {
    match value {
        Value::Object(map) => {
            let mut redacted = Map::with_capacity(map.len());
            for (key, field) in map {
                let mapped = if is_hidden(key, hidden) {
                    match field {
                        Value::Null => Value::Null,
                        Value::String(secret) => replace(secret),
                        other => replace(&other.to_string()),
                    }
                } else {
                    map_hidden(field, hidden, replace)
                };
                redacted.insert(key.clone(), mapped);
            }
            Value::Object(redacted)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| map_hidden(item, hidden, replace))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Collect the string form of every hidden field of `value`, at any depth.
fn collect_hidden_values(value: &Value, hidden: &[&str], values: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, field) in map {
                if is_hidden(key, hidden) {
                    if let Some(text) = field.as_str()
                        && text.chars().count() >= 2
                    {
                        values.push(text.to_owned());
                    }
                } else {
                    collect_hidden_values(field, hidden, values);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_hidden_values(item, hidden, values);
            }
        }
        _ => {}
    }
}

/// The lowercase hex SHA-256 of a string.
fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_hidden_fields_come_from_the_registry() {
        // Three rows declare sensitive fields.
        assert_eq!(
            hidden_fields("settings.update_provider"),
            vec![
                "credentialReference",
                "baseUrl",
                "apiKey",
                "apiKeySecret",
                "clientSecret",
                "password"
            ]
        );
        assert!(hidden_fields("artifact.export").contains(&"destinationPath"));
        assert!(hidden_fields("decision.resolve").contains(&"policyContextRef"));
        // A row with no sensitive fields hides nothing, and neither does an
        // unregistered kind.
        assert!(hidden_fields("task.start").is_empty());
        assert!(hidden_fields("adb.install").is_empty());
    }

    #[test]
    fn a_fingerprint_digests_a_secret_and_never_carries_it() {
        let hidden = hidden_fields("settings.update_provider");
        let payload = json!({
            "profile": { "baseUrl": "https://api.example.com/v1", "modelId": "m" },
            "apiKey": "[redacted]"
        });
        let fingerprinted = fingerprint_payload(&payload, &hidden);
        let text = serde_json::to_string(&fingerprinted).expect("json");
        assert!(!text.contains("[redacted]"), "{text}");
        assert!(!text.contains("api.example.com"), "{text}");
        assert_eq!(fingerprinted["profile"]["modelId"], "m");
        assert!(
            fingerprinted["apiKey"]
                .as_str()
                .expect("digest")
                .starts_with("sha256:"),
            "{text}"
        );
        // Two different secrets still fingerprint differently.
        let other = fingerprint_payload(&json!({ "apiKey": "another-secret-value" }), &hidden);
        assert_ne!(fingerprinted["apiKey"], other["apiKey"]);
    }

    #[test]
    fn a_redacted_payload_keeps_its_shape_and_loses_every_hidden_value() {
        let hidden = hidden_fields("artifact.export");
        let payload = json!({
            "destinationPath": "C:/Users/pavan/Desktop/out.apk",
            "signingIdentityRef": "signing-1",
            "artifactId": "artifact-1",
            "nested": [{ "destinationPath": "D:/elsewhere.apk" }]
        });
        let redacted = redact_payload(&payload, &hidden);
        let text = serde_json::to_string(&redacted).expect("json");
        assert!(!text.contains("out.apk"), "{text}");
        assert!(!text.contains("signing-1"), "{text}");
        assert!(!text.contains("elsewhere.apk"), "{text}");
        assert_eq!(redacted["artifactId"], "artifact-1");
        assert_eq!(redacted["destinationPath"], REDACTED);
        assert_eq!(redacted["nested"][0]["destinationPath"], REDACTED);
    }

    #[test]
    fn a_message_that_echoed_a_sensitive_value_is_scrubbed() {
        let hidden = hidden_fields("settings.update_provider");
        let payload = json!({ "profile": { "credentialReference": "keyring:provider/1" } });
        let message = "no credential is stored for keyring:provider/1; supply apiKey to store one";
        let scrubbed = scrub_message(message, &payload, &hidden);
        assert!(!scrubbed.contains("keyring:provider/1"), "{scrubbed}");
        assert!(scrubbed.contains(REDACTED), "{scrubbed}");
        // A message that echoes nothing sensitive is unchanged.
        assert_eq!(
            scrub_message("a safe message", &payload, &hidden),
            "a safe message"
        );
    }
}
