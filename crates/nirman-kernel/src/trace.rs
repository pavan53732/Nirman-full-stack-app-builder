//! `RuntimeTraceAnalyzer` and the bounded `FailureContextPackage`
//! (technical architecture §53.7, §63.2, §76.2; milestone M110).
//!
//! The analyzer captures structured process output, stack-trace references,
//! Logcat, ANRs, native crash reports, install failures, permission denials,
//! activity/service lifecycle events, and test-runner diagnostics. From them
//! it produces a stable [`FailureFingerprint`] and a bounded
//! [`FailureContextPackage`] to hand to the next authorized diagnostic or
//! coding worker.
//!
//! It holds no authority: it schedules nothing, persists nothing, and
//! produces no completion, promotion, or approval decision. Secrets, tokens,
//! and personal data are redacted before a trace line enters an excerpt, so
//! the package never carries raw credentials toward persistence or provider
//! submission (TA §53.7). Raw private reasoning is never required or
//! persisted (TA §76.2).

use crate::recovery::{FailureFamily, FailureFingerprint};
use nirman_domain::construction::PrivacyClassification;
use serde::{Deserialize, Serialize};

/// The bound on error-evidence entries one package carries.
pub const MAX_EVIDENCE_ENTRIES: usize = 16;
/// The bound on redacted excerpt lines one evidence entry carries.
pub const MAX_EXCERPT_LINES: usize = 12;
/// The bound on characters one redacted excerpt line keeps.
pub const MAX_EXCERPT_CHARS: usize = 240;
/// The bound on changed-file entries one package carries.
pub const MAX_CHANGED_FILES: usize = 64;
/// The bound on prior-strategy entries one package carries.
pub const MAX_PRIOR_STRATEGIES: usize = 32;
/// The bound on validation-result entries one package carries.
pub const MAX_VALIDATION_RESULTS: usize = 32;
/// The bound on next-action-constraint entries one package carries.
pub const MAX_NEXT_ACTION_CONSTRAINTS: usize = 16;

/// One diagnostic source `RuntimeTraceAnalyzer` captures (TA §53.7, §76.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceSource {
    /// Structured process output.
    ProcessOutput,
    /// A stack-trace reference.
    StackTrace,
    /// Emulator Logcat output.
    Logcat,
    /// An application-not-responding report.
    Anr,
    /// A native crash report.
    NativeCrash,
    /// An install failure.
    InstallFailure,
    /// A permission denial.
    PermissionDenial,
    /// An activity lifecycle event.
    ActivityLifecycle,
    /// A service lifecycle event.
    ServiceLifecycle,
    /// A test-runner diagnostic.
    TestRunnerDiagnostic,
}

impl TraceSource {
    /// Every source, in technical architecture §53.7 order.
    pub const ALL: [Self; 10] = [
        Self::ProcessOutput,
        Self::StackTrace,
        Self::Logcat,
        Self::Anr,
        Self::NativeCrash,
        Self::InstallFailure,
        Self::PermissionDenial,
        Self::ActivityLifecycle,
        Self::ServiceLifecycle,
        Self::TestRunnerDiagnostic,
    ];

    /// The canonical capture token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProcessOutput => "process_output",
            Self::StackTrace => "stack_trace",
            Self::Logcat => "logcat",
            Self::Anr => "anr",
            Self::NativeCrash => "native_crash",
            Self::InstallFailure => "install_failure",
            Self::PermissionDenial => "permission_denial",
            Self::ActivityLifecycle => "activity_lifecycle",
            Self::ServiceLifecycle => "service_lifecycle",
            Self::TestRunnerDiagnostic => "test_runner_diagnostic",
        }
    }

    /// Parse a capture token. Nothing else parses.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|source| source.as_str() == token)
    }
}

/// One captured trace.
///
/// `evidence_ref` names the stored evidence record the capture belongs to;
/// raw logs are referenced rather than inlined (BS §23.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TraceCapture {
    /// The diagnostic source.
    pub source: TraceSource,
    /// The evidence reference of the full captured output.
    pub evidence_ref: String,
    /// The trace lines as captured, before redaction.
    pub lines: Vec<String>,
}

/// The redacted, bounded error evidence of one capture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TraceEvidence {
    /// The diagnostic source.
    pub source: TraceSource,
    /// The evidence reference of the full captured output.
    pub evidence_ref: String,
    /// The redacted, bounded excerpt.
    pub excerpt: Vec<String>,
}

/// What the analyzer knows about the failure beyond the captured traces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureContextInput {
    /// The normalized command that failed.
    pub normalized_command: String,
    /// The process exit code, when one exists.
    pub exit_code: Option<i32>,
    /// The error class (for example a diagnostic code).
    pub error_class: String,
    /// The failure family.
    pub family: FailureFamily,
    /// The validation stage that reported the failure.
    pub validation_stage: String,
    /// The environment identity.
    pub environment_identity: String,
    /// The provider response class, for provider-backed failures.
    pub provider_response_class: Option<String>,
    /// The changed-file scope.
    pub changed_file_scope: Vec<String>,
    /// The prior strategies already attempted.
    pub prior_strategies: Vec<String>,
    /// The checkpoint identity.
    pub checkpoint: String,
    /// The validation results already recorded.
    pub validation_results: Vec<String>,
    /// The privacy classification of the failure context.
    pub privacy_classification: PrivacyClassification,
    /// The constraints the next authorized action must honor.
    pub next_action_constraints: Vec<String>,
}

/// The bounded `FailureContextPackage` (TA §63.2, §76.2).
///
/// Its eight contents are exactly the technical architecture list: the
/// relevant error evidence, changed-file scope, environment identity, prior
/// strategies, checkpoint, validation results, privacy classification, and
/// next-action constraints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FailureContextPackage {
    /// The relevant error evidence.
    pub error_evidence: Vec<TraceEvidence>,
    /// The changed-file scope.
    pub changed_file_scope: Vec<String>,
    /// The environment identity.
    pub environment_identity: String,
    /// The prior strategies.
    pub prior_strategies: Vec<String>,
    /// The checkpoint.
    pub checkpoint: String,
    /// The validation results.
    pub validation_results: Vec<String>,
    /// The privacy classification.
    pub privacy_classification: PrivacyClassification,
    /// The next-action constraints.
    pub next_action_constraints: Vec<String>,
}

/// The analyzer's product: the stable failure fingerprint and its package.
#[derive(Debug, Clone)]
pub struct FailureContext {
    /// The stable failure fingerprint.
    pub fingerprint: FailureFingerprint,
    /// The bounded failure-context package.
    pub package: FailureContextPackage,
}

/// The tokens redacted wherever they appear as a key of a `key=value` or
/// `key: value` pair, or after the `Bearer` authorization scheme.
const SECRET_KEYS: [&str; 9] = [
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "api-key",
    "authorization",
    "credential",
];

/// The placeholder a redacted secret becomes.
const REDACTED: &str = "[REDACTED]";
/// The placeholder a redacted e-mail address becomes.
const REDACTED_EMAIL: &str = "[REDACTED_EMAIL]";

/// `RuntimeTraceAnalyzer` (TA §53.7, §76.2).
///
/// The analyzer is a deterministic normalizer: the same traces and the same
/// input always produce the same fingerprint and the same package.
#[derive(Debug, Clone, Copy, Default)]
pub struct RuntimeTraceAnalyzer;

impl RuntimeTraceAnalyzer {
    /// Redact secrets, tokens, and e-mail addresses from one trace line.
    pub fn redact(line: &str) -> String {
        redact_secrets(&redact_emails(line))
    }

    /// The normalized stack-trace structure of the captured lines, outermost
    /// frame first, deduplicated.
    ///
    /// Each `at ` frame contributes its qualified symbol; line numbers and
    /// source positions are dropped, so the same failure at a moved line has
    /// the same structure.
    pub fn stack_structure(lines: &[String]) -> Vec<String> {
        let mut frames: Vec<String> = Vec::new();
        for line in lines {
            let Some(rest) = line.trim().strip_prefix("at ") else {
                continue;
            };
            let frame = rest.split('(').next().unwrap_or(rest).trim();
            if !is_qualified_symbol(frame) || frames.iter().any(|seen| seen == frame) {
                continue;
            }
            frames.push(frame.to_owned());
        }
        frames
    }

    /// Analyze captured traces into a stable failure fingerprint and a
    /// bounded failure-context package.
    pub fn analyze(captures: &[TraceCapture], input: &FailureContextInput) -> FailureContext {
        let evidence: Vec<TraceEvidence> = captures
            .iter()
            .take(MAX_EVIDENCE_ENTRIES)
            .map(|capture| TraceEvidence {
                source: capture.source,
                evidence_ref: capture.evidence_ref.clone(),
                excerpt: capture
                    .lines
                    .iter()
                    .take(MAX_EXCERPT_LINES)
                    .map(|line| bound_line(&Self::redact(line)))
                    .collect(),
            })
            .collect();
        let lines: Vec<String> = captures
            .iter()
            .flat_map(|capture| capture.lines.iter().cloned())
            .collect();
        let mut fingerprint = FailureFingerprint::new(
            input.normalized_command.clone(),
            input.family,
            input.error_class.clone(),
        );
        fingerprint.exit_code = input.exit_code;
        fingerprint.stack_trace_structure = Self::stack_structure(&lines);
        fingerprint.changed_file_set = input.changed_file_scope.clone();
        fingerprint.environment_state = input.environment_identity.clone();
        fingerprint.provider_response_class = input.provider_response_class.clone();
        fingerprint.validation_stage = input.validation_stage.clone();
        let package = FailureContextPackage {
            error_evidence: evidence,
            changed_file_scope: bounded(&input.changed_file_scope, MAX_CHANGED_FILES),
            environment_identity: input.environment_identity.clone(),
            prior_strategies: bounded(&input.prior_strategies, MAX_PRIOR_STRATEGIES),
            checkpoint: input.checkpoint.clone(),
            validation_results: bounded(&input.validation_results, MAX_VALIDATION_RESULTS),
            privacy_classification: input.privacy_classification,
            next_action_constraints: bounded(
                &input.next_action_constraints,
                MAX_NEXT_ACTION_CONSTRAINTS,
            ),
        };
        FailureContext {
            fingerprint,
            package,
        }
    }
}

fn bounded(values: &[String], limit: usize) -> Vec<String> {
    values.iter().take(limit).cloned().collect()
}

fn bound_line(line: &str) -> String {
    if line.chars().count() <= MAX_EXCERPT_CHARS {
        return line.to_owned();
    }
    let mut bounded_line: String = line.chars().take(MAX_EXCERPT_CHARS - 1).collect();
    bounded_line.push('…');
    bounded_line
}

fn is_qualified_symbol(candidate: &str) -> bool {
    if !candidate.contains('.') || candidate.chars().any(char::is_whitespace) {
        return false;
    }
    candidate.split('.').all(|segment| {
        !segment.is_empty()
            && segment
                .chars()
                .all(|character| character.is_alphanumeric() || "_$<>-".contains(character))
    })
}

/// Redact e-mail addresses: a local part, `@`, and a dotted domain.
fn redact_emails(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        let Some(offset) = bytes[cursor..].iter().position(|byte| *byte == b'@') else {
            out.push_str(&line[cursor..]);
            break;
        };
        let at = cursor + offset;
        let local_start = bytes[..at]
            .iter()
            .rposition(|byte| !(byte.is_ascii_alphanumeric() || b"._%+-".contains(byte)))
            .map_or(0, |index| index + 1);
        let mut domain_end = at + 1;
        while domain_end < bytes.len()
            && (bytes[domain_end].is_ascii_alphanumeric()
                || bytes[domain_end] == b'.'
                || bytes[domain_end] == b'-')
        {
            domain_end += 1;
        }
        let domain = &line[at + 1..domain_end];
        let has_local = local_start < at;
        let has_domain = domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.');
        if has_local && has_domain {
            out.push_str(&line[cursor..local_start]);
            out.push_str(REDACTED_EMAIL);
            cursor = domain_end;
        } else {
            out.push_str(&line[cursor..=at]);
            cursor = at + 1;
        }
    }
    out
}

/// Redact `key=value`, `key: value`, and `Bearer <token>` secrets.
fn redact_secrets(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        let rest = &lower[cursor..];
        let mut hit: Option<(usize, usize, bool)> = None;
        for key in SECRET_KEYS {
            if let Some(offset) = rest.find(key) {
                let at = cursor + offset;
                let bounded_left = at == 0 || !bytes[at - 1].is_ascii_alphanumeric();
                if bounded_left && hit.map_or(true, |(best, _, _)| at < best) {
                    hit = Some((at, key.len(), false));
                }
            }
        }
        if let Some(offset) = rest.find("bearer ") {
            let at = cursor + offset;
            let bounded_left = at == 0 || !bytes[at - 1].is_ascii_alphanumeric();
            if bounded_left && hit.map_or(true, |(best, _, _)| at < best) {
                hit = Some((at, "bearer ".len(), true));
            }
        }
        let Some((at, key_len, bearer)) = hit else {
            out.push_str(&line[cursor..]);
            break;
        };
        if bearer {
            out.push_str(&line[cursor..at + key_len]);
            let value_start = at + key_len;
            let mut value_end = value_start;
            while value_end < bytes.len() && !bytes[value_end].is_ascii_whitespace() {
                value_end += 1;
            }
            if value_end > value_start {
                out.push_str(REDACTED);
                cursor = value_end;
            } else {
                cursor = value_start;
            }
            continue;
        }
        let mut separator = at + key_len;
        while separator < bytes.len() && bytes[separator] == b' ' {
            separator += 1;
        }
        if matches!(bytes.get(separator), Some(b'=') | Some(b':')) {
            out.push_str(&line[cursor..separator + 1]);
            let mut value_start = separator + 1;
            while value_start < bytes.len() && matches!(bytes[value_start], b' ' | b'"' | b'\'') {
                value_start += 1;
            }
            let mut value_end = value_start;
            while value_end < bytes.len()
                && !matches!(
                    bytes[value_end],
                    b' ' | b'\t' | b',' | b';' | b'"' | b'\'' | b'}'
                )
            {
                value_end += 1;
            }
            if value_end > value_start {
                // A bare `Bearer` word is the authorization scheme, not the
                // secret: the secret is the token that follows it, so both
                // the scheme and the token collapse into one redaction.
                if lower[value_start..value_end] == *"bearer" {
                    let mut token_start = value_end;
                    while token_start < bytes.len() && matches!(bytes[token_start], b' ' | b'\t') {
                        token_start += 1;
                    }
                    let mut token_end = token_start;
                    while token_end < bytes.len()
                        && !matches!(
                            bytes[token_end],
                            b' ' | b'\t' | b',' | b';' | b'"' | b'\'' | b'}'
                        )
                    {
                        token_end += 1;
                    }
                    if token_end > token_start {
                        value_end = token_end;
                    }
                }
                out.push(' ');
                out.push_str(REDACTED);
                cursor = value_end;
            } else {
                cursor = separator + 1;
            }
        } else {
            out.push_str(&line[cursor..at + key_len]);
            cursor = at + key_len;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> FailureContextInput {
        FailureContextInput {
            normalized_command: "gradlew :app:compileDebugKotlin".to_owned(),
            exit_code: Some(1),
            error_class: "UNRESOLVED_REFERENCE".to_owned(),
            family: FailureFamily::Compile,
            validation_stage: "COMPILE".to_owned(),
            environment_identity: "windows-x64/jdk17/agp8.5".to_owned(),
            provider_response_class: None,
            changed_file_scope: vec!["app/src/main/java/MainActivity.kt".to_owned()],
            prior_strategies: vec!["strategy-a".to_owned()],
            checkpoint: "cp-1".to_owned(),
            validation_results: vec!["BUILD_FAILED".to_owned()],
            privacy_classification: PrivacyClassification::Internal,
            next_action_constraints: vec!["repair-scope: MainActivity.kt".to_owned()],
        }
    }

    fn captures() -> Vec<TraceCapture> {
        vec![
            TraceCapture {
                source: TraceSource::ProcessOutput,
                evidence_ref: "ev-build-1".to_owned(),
                lines: vec![
                    "e: file:///C:/ws/app/src/main/java/MainActivity.kt:42:5 Unresolved reference: greeter"
                        .to_owned(),
                    "BUILD FAILED in 12s".to_owned(),
                ],
            },
            TraceCapture {
                source: TraceSource::StackTrace,
                evidence_ref: "ev-trace-1".to_owned(),
                lines: vec![
                    "java.lang.IllegalStateException: boom".to_owned(),
                    "\tat com.example.MainActivity.onCreate(MainActivity.kt:42)".to_owned(),
                    "\tat com.example.App.start(App.kt:10)".to_owned(),
                    "\tat com.example.MainActivity.onCreate(MainActivity.kt:41)".to_owned(),
                ],
            },
        ]
    }

    #[test]
    fn the_analyzer_captures_the_ten_section_53_7_sources() {
        let mut tokens: Vec<&str> = TraceSource::ALL
            .into_iter()
            .map(TraceSource::as_str)
            .collect();
        tokens.sort_unstable();
        assert_eq!(
            tokens,
            vec![
                "activity_lifecycle",
                "anr",
                "install_failure",
                "logcat",
                "native_crash",
                "permission_denial",
                "process_output",
                "service_lifecycle",
                "stack_trace",
                "test_runner_diagnostic",
            ]
        );
        for source in TraceSource::ALL {
            assert_eq!(TraceSource::parse(source.as_str()), Some(source));
        }
        assert_eq!(TraceSource::parse("console"), None);
    }

    #[test]
    fn the_same_failure_yields_the_same_fingerprint_and_package() {
        let first = RuntimeTraceAnalyzer::analyze(&captures(), &input());
        let second = RuntimeTraceAnalyzer::analyze(&captures(), &input());
        assert_eq!(first.fingerprint.digest(), second.fingerprint.digest());
        assert!(first.fingerprint.same_failure_as(&second.fingerprint));
        assert_eq!(first.package, second.package);
        assert_eq!(first.fingerprint.family, FailureFamily::Compile);
        assert_eq!(first.fingerprint.exit_code, Some(1));
        assert_eq!(first.fingerprint.error_class, "UNRESOLVED_REFERENCE");
        assert_eq!(first.fingerprint.validation_stage, "COMPILE");
        // A moved line number is the same failure: the structure drops it.
        let mut moved = captures();
        moved[1].lines[1] = "\tat com.example.MainActivity.onCreate(MainActivity.kt:99)".to_owned();
        let third = RuntimeTraceAnalyzer::analyze(&moved, &input());
        assert_eq!(first.fingerprint.digest(), third.fingerprint.digest());
    }

    #[test]
    fn the_stack_trace_structure_is_normalized_deduplicated_and_outermost_first() {
        let lines: Vec<String> = captures()[1].lines.clone();
        assert_eq!(
            RuntimeTraceAnalyzer::stack_structure(&lines),
            vec![
                "com.example.MainActivity.onCreate".to_owned(),
                "com.example.App.start".to_owned()
            ]
        );
        assert!(RuntimeTraceAnalyzer::stack_structure(&["BUILD FAILED".to_owned()]).is_empty());
        assert_eq!(
            RuntimeTraceAnalyzer::analyze(&captures(), &input())
                .fingerprint
                .stack_trace_structure,
            vec![
                "com.example.MainActivity.onCreate".to_owned(),
                "com.example.App.start".to_owned()
            ]
        );
    }

    #[test]
    fn secrets_and_personal_data_are_redacted_before_the_package_forms() {
        assert_eq!(
            RuntimeTraceAnalyzer::redact("Authorization: Bearer sk-live-1234567890"),
            "Authorization: [REDACTED]"
        );
        assert_eq!(
            RuntimeTraceAnalyzer::redact("mapsApiKey -> api_key=AIzaSySECRET value"),
            "mapsApiKey -> api_key= [REDACTED] value"
        );
        assert_eq!(
            RuntimeTraceAnalyzer::redact("password=hunter2 token: abc.def"),
            "password= [REDACTED] token: [REDACTED]"
        );
        assert_eq!(
            RuntimeTraceAnalyzer::redact("contact alice@example.com for access"),
            "contact [REDACTED_EMAIL] for access"
        );
        // A word that merely contains a key name is not an assignment.
        assert_eq!(
            RuntimeTraceAnalyzer::redact("token rotation completed"),
            "token rotation completed"
        );
        let capture = TraceCapture {
            source: TraceSource::Logcat,
            evidence_ref: "ev-log-1".to_owned(),
            lines: vec!["D okhttp: Authorization: Bearer sk-live-1234567890".to_owned()],
        };
        let context = RuntimeTraceAnalyzer::analyze(&[capture], &input());
        let excerpt = &context.package.error_evidence[0].excerpt;
        assert_eq!(excerpt.len(), 1);
        assert!(!excerpt[0].contains("sk-live-1234567890"));
        assert!(excerpt[0].contains(REDACTED));
    }

    #[test]
    fn the_package_carries_its_eight_contents_in_camel_case() {
        let context = RuntimeTraceAnalyzer::analyze(&captures(), &input());
        let json = serde_json::to_value(&context.package).expect("serializes");
        let object = json.as_object().expect("object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "changedFileScope",
                "checkpoint",
                "environmentIdentity",
                "errorEvidence",
                "nextActionConstraints",
                "priorStrategies",
                "privacyClassification",
                "validationResults",
            ]
        );
        assert_eq!(object["checkpoint"], "cp-1");
        assert_eq!(object["priorStrategies"], serde_json::json!(["strategy-a"]));
        assert_eq!(
            object["validationResults"],
            serde_json::json!(["BUILD_FAILED"])
        );
        assert_eq!(object["privacyClassification"], "internal");
        assert_eq!(
            object["nextActionConstraints"],
            serde_json::json!(["repair-scope: MainActivity.kt"])
        );
        assert_eq!(object["errorEvidence"][0]["source"], "process_output");
        assert_eq!(object["errorEvidence"][0]["evidenceRef"], "ev-build-1");
    }

    #[test]
    fn the_package_is_bounded_and_the_bounds_drop_nothing_of_the_fingerprint() {
        let capture = TraceCapture {
            source: TraceSource::ProcessOutput,
            evidence_ref: "ev-1".to_owned(),
            lines: (0..64).map(|index| format!("line {index}")).collect(),
        };
        let mut wide = input();
        wide.changed_file_scope = (0..200).map(|index| format!("File{index}.kt")).collect();
        wide.prior_strategies = (0..200).map(|index| format!("strategy-{index}")).collect();
        wide.validation_results = (0..200).map(|index| format!("result-{index}")).collect();
        wide.next_action_constraints = (0..200)
            .map(|index| format!("constraint-{index}"))
            .collect();
        let long_line = "x".repeat(MAX_EXCERPT_CHARS * 2);
        let many = vec![capture.clone(); MAX_EVIDENCE_ENTRIES + 4];
        let context = RuntimeTraceAnalyzer::analyze(&many, &wide);
        assert_eq!(context.package.error_evidence.len(), MAX_EVIDENCE_ENTRIES);
        assert_eq!(
            context.package.error_evidence[0].excerpt.len(),
            MAX_EXCERPT_LINES
        );
        assert_eq!(context.package.changed_file_scope.len(), MAX_CHANGED_FILES);
        assert_eq!(context.package.prior_strategies.len(), MAX_PRIOR_STRATEGIES);
        assert_eq!(
            context.package.validation_results.len(),
            MAX_VALIDATION_RESULTS
        );
        assert_eq!(
            context.package.next_action_constraints.len(),
            MAX_NEXT_ACTION_CONSTRAINTS
        );
        // The fingerprint still covers the whole changed-file set.
        assert_eq!(context.fingerprint.changed_file_set.len(), 200);
        let long_capture = TraceCapture {
            source: TraceSource::ProcessOutput,
            evidence_ref: "ev-long".to_owned(),
            lines: vec![long_line],
        };
        let bounded = RuntimeTraceAnalyzer::analyze(&[long_capture], &input());
        assert_eq!(
            bounded.package.error_evidence[0].excerpt[0].chars().count(),
            MAX_EXCERPT_CHARS
        );
    }

    #[test]
    fn a_failure_with_no_capture_keeps_its_fingerprint_without_invented_evidence() {
        let context = RuntimeTraceAnalyzer::analyze(&[], &input());
        assert!(context.package.error_evidence.is_empty());
        assert!(context.fingerprint.stack_trace_structure.is_empty());
        assert_eq!(context.fingerprint.exit_code, Some(1));
        assert_eq!(
            context.package.environment_identity,
            "windows-x64/jdk17/agp8.5"
        );
        let with_trace = RuntimeTraceAnalyzer::analyze(&captures(), &input());
        assert_ne!(
            context.fingerprint.digest(),
            with_trace.fingerprint.digest()
        );
    }
}
