//! The one-time launch token a supervisor writes to a worker's standard input
//! (TA §3.5, §57.11).
//!
//! The token never appears in argv or the environment: it is the first line of
//! stdin, it names the per-lease pipe, and it binds the handshake identity.
//! Its wire format is an implementation choice of this crate (the architecture
//! fixes the fields the handshake binds, not the token encoding): one JSON
//! object with camelCase fields.

use serde::{Deserialize, Serialize};

use crate::error::WorkerIpcError;

/// The default worker process memory limit: 2 GiB (build spec §80.3).
pub const DEFAULT_WORKER_MEMORY_LIMIT_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// The default Job Object active-process limit: one process, the worker
/// itself, so the worker cannot spawn (TA §3.5).
pub const DEFAULT_WORKER_ACTIVE_PROCESS_LIMIT: u32 = 1;

/// The length in bytes of a launch nonce: 16 bytes of OS entropy.
pub const LAUNCH_NONCE_LEN: usize = 16;

/// The wire length of a launch nonce: [`LAUNCH_NONCE_LEN`] bytes as hex.
pub const LAUNCH_NONCE_HEX_LEN: usize = LAUNCH_NONCE_LEN * 2;

/// Render a launch nonce as the canonical lowercase hex text the token and
/// handshake carry.
pub fn encode_launch_nonce(nonce: &[u8; LAUNCH_NONCE_LEN]) -> String {
    use std::fmt::Write as _;

    let mut text = String::with_capacity(LAUNCH_NONCE_HEX_LEN);
    for byte in nonce {
        // Writing to a String is infallible.
        let _ = write!(text, "{byte:02x}");
    }
    text
}

/// Decode a launch nonce from its hex text.
///
/// The text must be exactly [`LAUNCH_NONCE_HEX_LEN`] hexadecimal digits of
/// either case; anything else is a typed rejection. An absent nonce is not an
/// error: callers treat `None` as the backward-compatible "no nonce" case.
pub fn decode_launch_nonce(text: &str) -> Result<[u8; LAUNCH_NONCE_LEN], WorkerIpcError> {
    if !text.is_ascii() || text.len() != LAUNCH_NONCE_HEX_LEN {
        return Err(WorkerIpcError::InvalidLaunchNonce(format!(
            "launchNonce must be {LAUNCH_NONCE_HEX_LEN} hex digits encoding {LAUNCH_NONCE_LEN} bytes, got {} character(s)",
            text.chars().count()
        )));
    }
    let mut nonce = [0u8; LAUNCH_NONCE_LEN];
    for (index, byte) in nonce.iter_mut().enumerate() {
        let pair = &text[index * 2..index * 2 + 2];
        *byte = u8::from_str_radix(pair, 16).map_err(|_| {
            WorkerIpcError::InvalidLaunchNonce(format!("launchNonce is not hexadecimal: {text:?}"))
        })?;
    }
    Ok(nonce)
}

/// The physical limits the supervisor's Job Object enforces on the worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerLimits {
    /// Process memory limit in bytes.
    pub memory_limit_bytes: u64,
    /// Active-process limit, including the worker process itself.
    pub active_process_limit: u32,
}

impl Default for WorkerLimits {
    fn default() -> Self {
        Self {
            memory_limit_bytes: DEFAULT_WORKER_MEMORY_LIMIT_BYTES,
            active_process_limit: DEFAULT_WORKER_ACTIVE_PROCESS_LIMIT,
        }
    }
}

/// The one-time launch token presented on the worker's standard input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchToken {
    /// The per-lease pipe, either `\\.\pipe\<name>` or a bare `<name>`.
    pub pipe_path: String,
    /// The worker identity.
    pub worker_id: String,
    /// The lease the worker runs under.
    pub lease_id: String,
    /// The attempt within the lease.
    pub attempt_id: String,
    /// The worker role.
    pub role: String,
    /// The declared execution profile.
    pub execution_profile: String,
    /// The model profile the supervisor resolves for this worker.
    pub model_profile_id: String,
    /// The physical limits enforced by the Job Object.
    #[serde(default)]
    pub limits: WorkerLimits,
    /// The per-launch nonce, rendered as hex.
    ///
    /// The supervisor folds a fresh nonce into the retained launch-binding
    /// digest and presents the same nonce here so the worker can echo it in
    /// `HELLO`; the digest itself never travels. An older supervisor omits the
    /// field, so an absent nonce is valid and simply carries no binding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_nonce: Option<String>,
}

impl LaunchToken {
    /// Parse and validate a token line read from stdin.
    pub fn parse(line: &str) -> Result<Self, WorkerIpcError> {
        let token: Self = serde_json::from_str(line.trim())
            .map_err(|error| WorkerIpcError::InvalidLaunchToken(error.to_string()))?;
        token.validate()?;
        Ok(token)
    }

    /// Reject a token that omits a field the handshake binds.
    pub fn validate(&self) -> Result<(), WorkerIpcError> {
        let required = [
            ("pipePath", self.pipe_path.as_str()),
            ("workerId", self.worker_id.as_str()),
            ("leaseId", self.lease_id.as_str()),
            ("attemptId", self.attempt_id.as_str()),
            ("role", self.role.as_str()),
            ("executionProfile", self.execution_profile.as_str()),
            ("modelProfileId", self.model_profile_id.as_str()),
        ];
        for (field, value) in required {
            if value.trim().is_empty() {
                return Err(WorkerIpcError::InvalidLaunchToken(format!(
                    "{field} is empty"
                )));
            }
        }
        if self.limits.active_process_limit == 0 {
            return Err(WorkerIpcError::InvalidLaunchToken(
                "limits.activeProcessLimit must be at least 1".to_owned(),
            ));
        }
        // An absent nonce is the backward-compatible case; a present one must
        // be the canonical encoding so the echoed handshake value is exact.
        let _ = self.launch_nonce_bytes()?;
        // Validate the pipe spelling eagerly so a bad token fails before any
        // OS call.
        let _ = self.normalized_pipe_path()?;
        Ok(())
    }

    /// The launch nonce as bytes, or `None` when the token carries none.
    ///
    /// A present nonce that is not the canonical 16-byte hex encoding is a
    /// typed [`WorkerIpcError::InvalidLaunchNonce`].
    pub fn launch_nonce_bytes(&self) -> Result<Option<[u8; LAUNCH_NONCE_LEN]>, WorkerIpcError> {
        self.launch_nonce
            .as_deref()
            .map(decode_launch_nonce)
            .transpose()
    }

    /// The pipe path in the `\\.\pipe\<name>` form `OpenOptions` requires.
    ///
    /// A token may name the pipe either fully or as a bare name. A bare name
    /// must be a single segment; a path with a separator that is not already
    /// the local pipe prefix is rejected rather than silently rewritten.
    pub fn normalized_pipe_path(&self) -> Result<String, WorkerIpcError> {
        const PREFIX: &str = r"\\.\pipe\";
        let path = self.pipe_path.trim();
        if path.is_empty() {
            return Err(WorkerIpcError::InvalidLaunchToken(
                "pipePath is empty".to_owned(),
            ));
        }
        if let Some(name) = path.strip_prefix(PREFIX) {
            if name.is_empty() || name.contains(['\\', '/']) {
                return Err(WorkerIpcError::InvalidLaunchToken(format!(
                    "pipePath {path:?} is not a single local pipe name"
                )));
            }
            return Ok(format!("{PREFIX}{name}"));
        }
        if path.contains(['\\', '/']) {
            return Err(WorkerIpcError::InvalidLaunchToken(format!(
                "pipePath {path:?} must be a bare pipe name or start with {PREFIX}"
            )));
        }
        Ok(format!("{PREFIX}{path}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token_line() -> String {
        serde_json::json!({
            "pipePath": "nirman-worker-lease-7",
            "workerId": "worker-1",
            "leaseId": "lease-7",
            "attemptId": "attempt-2",
            "role": "UI_WORKER",
            "executionProfile": "workspace-write",
            "modelProfileId": "profile-a",
            "limits": { "memoryLimitBytes": 2147483648u64, "activeProcessLimit": 1 }
        })
        .to_string()
    }

    #[test]
    fn parses_a_complete_token() {
        let token = LaunchToken::parse(&token_line()).expect("token");
        assert_eq!(token.worker_id, "worker-1");
        assert_eq!(token.lease_id, "lease-7");
        assert_eq!(token.attempt_id, "attempt-2");
        assert_eq!(token.limits, WorkerLimits::default());
    }

    #[test]
    fn rejects_missing_identity_fields() {
        let line = serde_json::json!({
            "pipePath": "pipe",
            "workerId": "",
            "leaseId": "lease",
            "attemptId": "attempt",
            "role": "role",
            "executionProfile": "profile",
            "modelProfileId": "model"
        })
        .to_string();
        assert!(matches!(
            LaunchToken::parse(&line),
            Err(WorkerIpcError::InvalidLaunchToken(_))
        ));
    }

    #[test]
    fn rejects_malformed_json() {
        assert!(matches!(
            LaunchToken::parse("not json"),
            Err(WorkerIpcError::InvalidLaunchToken(_))
        ));
    }

    #[test]
    fn limits_default_when_omitted() {
        let line = serde_json::json!({
            "pipePath": "pipe",
            "workerId": "worker",
            "leaseId": "lease",
            "attemptId": "attempt",
            "role": "role",
            "executionProfile": "profile",
            "modelProfileId": "model"
        })
        .to_string();
        let token = LaunchToken::parse(&line).expect("token");
        assert_eq!(token.limits, WorkerLimits::default());
        assert_eq!(token.limits.memory_limit_bytes, 2 * 1024 * 1024 * 1024);
        assert_eq!(token.limits.active_process_limit, 1);
    }

    #[test]
    fn normalizes_bare_names_and_full_paths() {
        let mut token = LaunchToken::parse(&token_line()).expect("token");
        assert_eq!(
            token.normalized_pipe_path().expect("path"),
            r"\\.\pipe\nirman-worker-lease-7"
        );

        token.pipe_path = r"\\.\pipe\already-qualified".to_owned();
        assert_eq!(
            token.normalized_pipe_path().expect("path"),
            r"\\.\pipe\already-qualified"
        );
    }

    #[test]
    fn rejects_a_pipe_path_with_a_foreign_prefix() {
        let mut token = LaunchToken::parse(&token_line()).expect("token");
        token.pipe_path = r"\\server\pipe\name".to_owned();
        assert!(matches!(
            token.normalized_pipe_path(),
            Err(WorkerIpcError::InvalidLaunchToken(_))
        ));
    }

    #[test]
    fn a_launch_nonce_round_trips_through_the_token() {
        let nonce = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        let text = encode_launch_nonce(&nonce);
        assert_eq!(text.len(), LAUNCH_NONCE_HEX_LEN);
        assert_eq!(text, "00112233445566778899aabbccddeeff");
        assert_eq!(decode_launch_nonce(&text).expect("decode"), nonce);

        let mut value: serde_json::Value = serde_json::from_str(&token_line()).expect("json");
        value["launchNonce"] = serde_json::json!(text);
        let token = LaunchToken::parse(&value.to_string()).expect("token");
        assert_eq!(token.launch_nonce.as_deref(), Some(text.as_str()));
        assert_eq!(token.launch_nonce_bytes().expect("bytes"), Some(nonce));

        // The token survives a full JSON round trip with the nonce intact.
        let reencoded = serde_json::to_string(&token).expect("encode");
        let reparsed = LaunchToken::parse(&reencoded).expect("reparse");
        assert_eq!(reparsed, token);
    }

    #[test]
    fn an_absent_launch_nonce_defaults_to_none() {
        let token = LaunchToken::parse(&token_line()).expect("token");
        assert_eq!(token.launch_nonce, None);
        assert_eq!(token.launch_nonce_bytes().expect("bytes"), None);
        // Serialization omits the field, so an older peer reads the same token.
        let value = serde_json::to_value(&token).expect("json");
        assert!(value.get("launchNonce").is_none());
    }

    #[test]
    fn rejects_a_malformed_launch_nonce() {
        let cases = [
            String::new(),
            "zz".to_owned(),
            "0".repeat(LAUNCH_NONCE_HEX_LEN - 1),
            "0".repeat(LAUNCH_NONCE_HEX_LEN + 1),
            "g".repeat(LAUNCH_NONCE_HEX_LEN),
            // 32 bytes, but not ASCII: must be rejected without panicking.
            "é".repeat(16),
        ];
        for bad in cases {
            assert!(
                matches!(
                    decode_launch_nonce(&bad),
                    Err(WorkerIpcError::InvalidLaunchNonce(_))
                ),
                "expected rejection of {bad:?}"
            );
            let mut token = LaunchToken::parse(&token_line()).expect("token");
            token.launch_nonce = Some(bad.clone());
            assert!(
                matches!(token.validate(), Err(WorkerIpcError::InvalidLaunchNonce(_))),
                "expected token rejection of {bad:?}"
            );
        }
    }

    #[test]
    fn uppercase_hex_decodes_to_the_same_bytes() {
        let lower = "00112233445566778899aabbccddeeff";
        let upper = lower.to_ascii_uppercase();
        assert_eq!(
            decode_launch_nonce(&upper).expect("decode"),
            decode_launch_nonce(lower).expect("decode")
        );
    }

    #[test]
    fn rejects_a_zero_active_process_limit() {
        let mut token = LaunchToken::parse(&token_line()).expect("token");
        token.limits.active_process_limit = 0;
        assert!(matches!(
            token.validate(),
            Err(WorkerIpcError::InvalidLaunchToken(_))
        ));
    }
}
