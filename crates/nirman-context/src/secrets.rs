//! `RedactionFilter`: the mandatory finalization stage that strips secrets
//! and credentials before model-gateway dispatch (TA §59.1, BS §74).
//!
//! The filter is deterministic: it recognizes a fixed set of credential
//! shapes and never consults a model, a clock, or any mutable state. It
//! produces [`Redaction`] records for the assembled package's `redactions`
//! field, so a redaction is always visible in the package rather than a
//! silent rewrite.
//!
//! Detection is deliberately conservative. A credential-shaped *value* is
//! required: a quoted assignment, a known provider prefix, a bearer token, a
//! cloud access-key id, a JSON web token, or a PEM private-key block.
//! Ordinary source such as `let token = compute();` is left untouched.

use crate::package::{Redaction, RedactionReason};

/// The kind of credential a redaction removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum SecretKind {
    /// A PEM private-key block.
    PrivateKey,
    /// A password or keystore secret assignment.
    #[default]
    Password,
    /// An API key or provider token.
    ApiKey,
    /// An `Authorization: Bearer` token.
    BearerToken,
    /// A cloud access-key id.
    CloudAccessKey,
    /// A JSON web token.
    JsonWebToken,
}

impl SecretKind {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PrivateKey => "PRIVATE_KEY",
            Self::Password => "PASSWORD",
            Self::ApiKey => "API_KEY",
            Self::BearerToken => "BEARER_TOKEN",
            Self::CloudAccessKey => "CLOUD_ACCESS_KEY",
            Self::JsonWebToken => "JSON_WEB_TOKEN",
        }
    }

    /// The redaction reason recorded for this kind.
    pub const fn reason(self) -> RedactionReason {
        match self {
            Self::PrivateKey | Self::Password => RedactionReason::Credential,
            Self::ApiKey | Self::BearerToken | Self::CloudAccessKey | Self::JsonWebToken => {
                RedactionReason::Secret
            }
        }
    }

    /// The replacement marker written in place of the removed value.
    pub const fn replacement(self) -> &'static str {
        match self.reason() {
            RedactionReason::Secret => "[REDACTED:SECRET]",
            RedactionReason::Credential => "[REDACTED:CREDENTIAL]",
            RedactionReason::PrivateContent => "[REDACTED:PRIVATE_CONTENT]",
        }
    }
}

/// The output of one filter pass.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FilteredContent {
    /// The content with every recognized credential replaced.
    pub text: String,
    /// One record per redaction, in application order.
    pub redactions: Vec<Redaction>,
    /// The declared excluded content classes this pass matched.
    pub excluded_classes_hit: Vec<String>,
}

impl FilteredContent {
    /// Whether anything was redacted.
    pub fn is_redacted(&self) -> bool {
        !self.redactions.is_empty()
    }
}

/// Strips secrets and credentials from context content (TA §59.1).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RedactionFilter {
    excluded_content_classes: Vec<String>,
}

impl RedactionFilter {
    /// A filter with no excluded-class policy.
    pub fn new() -> Self {
        Self::default()
    }

    /// Declare the `excludedContentClasses` of the active
    /// `ContextCachePolicy`. A class token matching a redaction reason
    /// (`SECRET`, `CREDENTIAL`, `PRIVATE_CONTENT`) is reported in
    /// [`FilteredContent::excluded_classes_hit`].
    #[must_use]
    pub fn with_excluded_content_classes(mut self, classes: Vec<String>) -> Self {
        self.excluded_content_classes = classes;
        self
    }

    /// Filter one item's content.
    ///
    /// `item_id` is recorded on each redaction when the content belongs to a
    /// package item.
    pub fn filter(&self, item_id: Option<&str>, content: &str) -> FilteredContent {
        let mut out: Vec<String> = Vec::new();
        let mut redactions: Vec<Redaction> = Vec::new();
        let mut in_private_key = false;
        let mut private_key_started = false;

        for line in content.split_inclusive('\n') {
            let line_without_newline = line.strip_suffix('\n').unwrap_or(line);
            if in_private_key {
                if line_without_newline.contains("-----END")
                    && line_without_newline.contains("-----")
                {
                    in_private_key = false;
                }
                continue;
            }
            if is_private_key_begin(line_without_newline) {
                // A block that begins and ends on one line is fully removed
                // without swallowing the rest of the content.
                let ends_here = line_without_newline.contains("-----END");
                in_private_key = !ends_here;
                if !private_key_started {
                    private_key_started = true;
                    push_redaction(&mut redactions, item_id, SecretKind::PrivateKey);
                    let newline = if line.ends_with('\n') { "\n" } else { "" };
                    out.push(format!("{}{newline}", SecretKind::PrivateKey.replacement()));
                }
                continue;
            }
            let (filtered, found) = redact_line(line_without_newline);
            for kind in found {
                push_redaction(&mut redactions, item_id, kind);
            }
            out.push(filtered);
            if line.ends_with('\n') {
                out.push(String::from("\n"));
            }
        }
        let text: String = out.into_iter().collect();
        let mut excluded_classes_hit: Vec<String> = Vec::new();
        for redaction in &redactions {
            let token = redaction.reason.as_str();
            if self
                .excluded_content_classes
                .iter()
                .any(|class| class == token)
                && !excluded_classes_hit.iter().any(|hit| hit == token)
            {
                excluded_classes_hit.push(token.to_string());
            }
        }
        FilteredContent {
            text,
            redactions,
            excluded_classes_hit,
        }
    }
}

fn push_redaction(redactions: &mut Vec<Redaction>, item_id: Option<&str>, kind: SecretKind) {
    redactions.push(Redaction {
        item_id: item_id.map(str::to_string),
        reason: kind.reason(),
        replacement: kind.replacement().to_string(),
    });
}

fn is_private_key_begin(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with("-----BEGIN") && trimmed.contains("PRIVATE KEY-----")
}

const SECRET_KEY_NAMES: &[&str] = &[
    "api_key",
    "api-key",
    "apikey",
    "secret",
    "client_secret",
    "clientsecret",
    "access_token",
    "auth_token",
    "token",
    "private_key",
    "storepassword",
    "store_password",
    "keypassword",
    "key_password",
    "keystore_password",
    "password",
    "passwd",
    "credential",
];

const PASSWORD_KEY_NAMES: &[&str] = &[
    "password",
    "passwd",
    "storepassword",
    "store_password",
    "keypassword",
    "key_password",
    "keystore_password",
];

fn redact_line(line: &str) -> (String, Vec<SecretKind>) {
    let mut kinds: Vec<SecretKind> = Vec::new();
    // A private-key line is handled by the block scanner.
    let mut result = redact_assignment(line, &mut kinds);
    result = redact_bearer(&result, &mut kinds);
    result = redact_cloud_access_key(&result, &mut kinds);
    result = redact_json_web_token(&result, &mut kinds);
    result = redact_provider_token(&result, &mut kinds);
    (result, kinds)
}

fn is_placeholder(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    value.is_empty()
        || value.starts_with('$')
        || value.starts_with('<')
        || value.starts_with('{')
        || value.starts_with('%')
        || value.starts_with("[REDACTED")
        || lower.contains("your_")
        || lower.contains("your-")
        || lower.contains("example")
        || lower.contains("changeme")
        || lower.contains("placeholder")
        || lower.contains("redacted")
        || lower.chars().all(|c| c == 'x' || c == '*' || c == '.')
}

/// Redact `key = "value"` / `key: value` for credential-named keys.
fn redact_assignment(line: &str, kinds: &mut Vec<SecretKind>) -> String {
    let mut result = line.to_string();
    for key in SECRET_KEY_NAMES {
        let Some(position) = find_key(&result, key) else {
            continue;
        };
        let after_key = position + key.len();
        let rest = &result[after_key..];
        let Some((value_start_rel, quote)) = assignment_value_start(rest) else {
            continue;
        };
        let value_start = after_key + value_start_rel;
        let value_region = &result[value_start..];
        let (value, value_len) = match quote {
            Some(quote_char) => {
                let body = &value_region[1..];
                match body.find(quote_char) {
                    Some(end) => (&body[..end], end + 2),
                    None => continue,
                }
            }
            None => {
                let end = value_region
                    .find(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == ')')
                    .unwrap_or(value_region.len());
                let value = &value_region[..end];
                // An unquoted value is a credential only when it looks like
                // one opaque literal, never an expression such as
                // `compute()` or `config.lookup("name")`.
                if !value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '/' | '='))
                {
                    continue;
                }
                (value, end)
            }
        };
        let min_len = if PASSWORD_KEY_NAMES.contains(&key.to_ascii_lowercase().as_str()) {
            6
        } else {
            8
        };
        if value.len() < min_len || is_placeholder(value) || value.contains(char::is_whitespace) {
            continue;
        }
        let kind = if PASSWORD_KEY_NAMES.contains(&key.to_ascii_lowercase().as_str()) {
            SecretKind::Password
        } else {
            SecretKind::ApiKey
        };
        let end = value_start + value_len;
        result.replace_range(value_start..end, kind.replacement());
        kinds.push(kind);
        break;
    }
    result
}

fn find_key(haystack: &str, key: &str) -> Option<usize> {
    let lower = haystack.to_ascii_lowercase();
    let key = key.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let needle = key.as_bytes();
    let mut start = 0;
    while let Some(found) = lower[start..].find(&key) {
        let position = start + found;
        let before_ok = position == 0
            || !bytes[position - 1].is_ascii_alphanumeric() && bytes[position - 1] != b'_';
        let after = position + needle.len();
        let after_ok =
            after >= bytes.len() || !bytes[after].is_ascii_alphanumeric() && bytes[after] != b'_';
        if before_ok && after_ok {
            return Some(position);
        }
        start = position + 1;
    }
    None
}

/// Where an assignment value starts after a key, and whether it is quoted.
fn assignment_value_start(rest: &str) -> Option<(usize, Option<char>)> {
    let mut offset = 0;
    for (index, character) in rest.char_indices() {
        match character {
            ' ' | '\t' => offset = index + character.len_utf8(),
            '=' | ':' => {
                offset = index + character.len_utf8();
                break;
            }
            _ => return None,
        }
    }
    if offset == 0 {
        return None;
    }
    let tail = &rest[offset..];
    let trimmed = tail.trim_start();
    let skipped = tail.len() - trimmed.len();
    let start = offset + skipped;
    if trimmed.starts_with('"') || trimmed.starts_with('\'') {
        Some((start, trimmed.chars().next()))
    } else if trimmed.is_empty() {
        None
    } else {
        Some((start, None))
    }
}

fn redact_bearer(line: &str, kinds: &mut Vec<SecretKind>) -> String {
    let Some(position) = line.find("Bearer ") else {
        return line.to_string();
    };
    let value_start = position + "Bearer ".len();
    let value_end = line[value_start..]
        .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
        .map(|offset| value_start + offset)
        .unwrap_or(line.len());
    if value_end - value_start < 16 {
        return line.to_string();
    }
    kinds.push(SecretKind::BearerToken);
    let mut result = line.to_string();
    result.replace_range(
        value_start..value_end,
        SecretKind::BearerToken.replacement(),
    );
    result
}

fn redact_cloud_access_key(line: &str, kinds: &mut Vec<SecretKind>) -> String {
    let bytes = line.as_bytes();
    let mut index = 0;
    while index + 20 <= bytes.len() {
        if &bytes[index..index + 4] == b"AKIA"
            && bytes[index + 4..index + 20]
                .iter()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
        {
            kinds.push(SecretKind::CloudAccessKey);
            let mut result = line.to_string();
            result.replace_range(index..index + 20, SecretKind::CloudAccessKey.replacement());
            return result;
        }
        index += 1;
    }
    line.to_string()
}

fn redact_json_web_token(line: &str, kinds: &mut Vec<SecretKind>) -> String {
    let mut search_from = 0;
    while let Some(found) = line[search_from..].find("eyJ") {
        let start = search_from + found;
        let end = line[start..]
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',' || c == ')')
            .map(|offset| start + offset)
            .unwrap_or(line.len());
        let candidate = &line[start..end];
        let segments: Vec<&str> = candidate.split('.').collect();
        if segments.len() == 3
            && candidate.len() >= 40
            && segments.iter().all(|segment| !segment.is_empty())
        {
            kinds.push(SecretKind::JsonWebToken);
            let mut result = line.to_string();
            result.replace_range(start..end, SecretKind::JsonWebToken.replacement());
            return result;
        }
        search_from = start + 3;
    }
    line.to_string()
}

const PROVIDER_TOKEN_PREFIXES: &[&str] = &[
    "ghp_",
    "gho_",
    "ghs_",
    "ghu_",
    "github_pat_",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xoxr-",
    "xoxs-",
    "sk-",
];

fn redact_provider_token(line: &str, kinds: &mut Vec<SecretKind>) -> String {
    for prefix in PROVIDER_TOKEN_PREFIXES {
        let Some(position) = line.find(prefix) else {
            continue;
        };
        let start = position;
        let end = line[start..]
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',' || c == ')')
            .map(|offset| start + offset)
            .unwrap_or(line.len());
        if end - start < prefix.len() + 12 {
            continue;
        }
        kinds.push(SecretKind::ApiKey);
        let mut result = line.to_string();
        result.replace_range(start..end, SecretKind::ApiKey.replacement());
        return result;
    }
    line.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_source_is_untouched() {
        let source = "let token = compute();\nlet secret = config.lookup(\"name\");\n";
        let filtered = RedactionFilter::new().filter(Some("a"), source);
        assert_eq!(filtered.text, source);
        assert!(filtered.redactions.is_empty());
        assert!(!filtered.is_redacted());
    }

    #[test]
    fn quoted_api_key_assignment_is_redacted() {
        let content = "api_key = \"sk-abcdefghijklmnop\"\n";
        let filtered = RedactionFilter::new().filter(Some("a"), content);
        assert!(!filtered.text.contains("abcdefghijklmnop"));
        assert!(filtered.text.contains("[REDACTED:SECRET]"));
        assert_eq!(filtered.redactions.len(), 1);
        assert_eq!(filtered.redactions[0].reason, RedactionReason::Secret);
        assert_eq!(filtered.redactions[0].item_id.as_deref(), Some("a"));
    }

    #[test]
    fn password_assignment_is_credential() {
        let content = "storePassword=sup3rs3cret\n";
        let filtered = RedactionFilter::new().filter(None, content);
        assert!(!filtered.text.contains("sup3rs3cret"));
        assert_eq!(filtered.redactions[0].reason, RedactionReason::Credential);
    }

    #[test]
    fn placeholders_are_not_secrets() {
        for content in [
            "api_key = \"${API_KEY}\"\n",
            "password = \"changeme\"\n",
            "token = \"your-token-here\"\n",
            "secret = \"<redacted>\"\n",
        ] {
            let filtered = RedactionFilter::new().filter(None, content);
            assert!(filtered.redactions.is_empty(), "{content} is a placeholder");
        }
    }

    #[test]
    fn private_key_block_is_fully_removed() {
        let content = "before\n-----BEGIN RSA PRIVATE KEY-----\nMIIEpAIBAAKCAQEA\nmoredata\n-----END RSA PRIVATE KEY-----\nafter\n";
        let filtered = RedactionFilter::new().filter(Some("k"), content);
        assert!(filtered.text.starts_with("before\n"));
        assert!(filtered.text.ends_with("after\n"));
        assert!(!filtered.text.contains("MIIEpAIBAAKCAQEA"));
        assert!(!filtered.text.contains("BEGIN RSA"));
        assert_eq!(filtered.redactions.len(), 1);
        assert_eq!(filtered.redactions[0].reason, RedactionReason::Credential);
    }

    #[test]
    fn a_single_line_private_key_does_not_swallow_following_content() {
        let content = "-----BEGIN PRIVATE KEY-----abc-----END PRIVATE KEY-----\nvisible\n";
        let filtered = RedactionFilter::new().filter(None, content);
        assert!(filtered.text.contains("visible"));
        assert!(!filtered.text.contains("abc"));
        assert_eq!(filtered.redactions.len(), 1);
    }

    #[test]
    fn bearer_cloud_and_jwt_tokens_are_redacted() {
        let bearer =
            RedactionFilter::new().filter(None, "Authorization: Bearer abcdefghijklmnopqrstuvwx\n");
        assert!(bearer.text.contains("[REDACTED:SECRET]"));
        assert!(!bearer.text.contains("abcdefghijklmnopqrstuvwx"));

        let cloud = RedactionFilter::new().filter(None, "id = AKIAIOSFODNN7EXAMPLE\n");
        assert!(!cloud.text.contains("AKIAIOSFODNN7EXAMPLE"));
        assert_eq!(cloud.redactions[0].reason, RedactionReason::Secret);

        let jwt = RedactionFilter::new().filter(
            None,
            "token: eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghij\n",
        );
        assert!(!jwt.text.contains("eyJhbGciOiJIUzI1NiJ9"));
    }

    #[test]
    fn filtering_is_deterministic() {
        let content = "api_key = \"sk-abcdefghijklmnop\"\nBearer abcdefghijklmnopqrst\n";
        let filter = RedactionFilter::new();
        assert_eq!(
            filter.filter(Some("a"), content),
            filter.filter(Some("a"), content)
        );
    }

    #[test]
    fn excluded_content_classes_are_reported() {
        let filter = RedactionFilter::new()
            .with_excluded_content_classes(vec!["SECRET".into(), "PRIVATE_CONTENT".into()]);
        let filtered = filter.filter(None, "api_key = \"sk-abcdefghijklmnop\"\n");
        assert_eq!(filtered.excluded_classes_hit, vec!["SECRET".to_string()]);
    }
}
