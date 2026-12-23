//! The deterministic policy engine.
//!
//! Rule precedence is fixed and cannot be reordered by a request:
//!
//! ```text
//! DENY  >  ASK  >  ALLOW
//! ```
//!
//! Every rule that matches a request is collected; the highest-precedence
//! outcome wins, and among equal outcomes the first rule in evaluation order
//! wins. An explicit deny can therefore never be bypassed by an allow rule,
//! regardless of worker role, sandbox profile, or declared risk class.

use crate::PolicyError;
use crate::PolicyOutcome;
use crate::command::validate_command;
use crate::network::NetworkCategory;
use crate::path::{
    Containment, PhysicalPath, containment, is_personal_directory, is_protected_path,
    normalize_lexical, resolve_physical,
};
use crate::request::{OperationKind, PolicyDecision, PolicyRequest};
use crate::risk::RiskClass;
use crate::sandbox::SandboxProfile;
use std::path::{Path, PathBuf};

/// Command fragments treated as destructive for risk classification. This is
/// a conservative heuristic, not an allowlist.
const DESTRUCTIVE_FRAGMENTS: &[&str] = &[
    "bcdedit",
    "del /f",
    "del /q",
    "diskpart",
    "drop database",
    "format ",
    "git push",
    "git reset --hard",
    "reboot",
    "reg delete",
    "rm -r",
    "rm -rf",
    "rmdir /s",
    "shutdown",
    "taskkill",
];

/// The precedence rank of an outcome. Higher wins.
const fn precedence(outcome: PolicyOutcome) -> u8 {
    match outcome {
        PolicyOutcome::Allow => 0,
        PolicyOutcome::Ask => 1,
        PolicyOutcome::Deny => 2,
    }
}

struct Candidate {
    outcome: PolicyOutcome,
    rule: &'static str,
    reason: String,
}

impl Candidate {
    fn allow(rule: &'static str, reason: impl Into<String>) -> Self {
        Self {
            outcome: PolicyOutcome::Allow,
            rule,
            reason: reason.into(),
        }
    }

    fn deny(rule: &'static str, reason: impl Into<String>) -> Self {
        Self {
            outcome: PolicyOutcome::Deny,
            rule,
            reason: reason.into(),
        }
    }
}

/// The policy authority: evaluates requests against the workspace, external
/// grants, and the approved package sources.
#[derive(Debug, Clone)]
pub struct PolicyEngine {
    workspace_root: PathBuf,
    workspace_root_valid: bool,
    granted_external_paths: Vec<PathBuf>,
    approved_package_sources: Vec<String>,
}

impl PolicyEngine {
    /// Creates an engine for `workspace_root`.
    ///
    /// The root is lexically normalized and must be absolute and must not
    /// escape the filesystem root; [`try_new`](Self::try_new) reports an
    /// invalid root as an error. This constructor keeps its infallible
    /// signature for existing callers: when the root is invalid the engine is
    /// built in a fail-closed state and denies every request with the rule
    /// `workspace.invalid`.
    #[must_use]
    pub fn new(workspace_root: impl Into<PathBuf>) -> Self {
        let requested = workspace_root.into();
        match Self::checked_root(&requested) {
            Ok(normalized) => Self::with_root(normalized),
            Err(_) => Self {
                workspace_root: requested,
                workspace_root_valid: false,
                granted_external_paths: Vec::new(),
                approved_package_sources: Vec::new(),
            },
        }
    }

    /// Creates an engine for `workspace_root`, refusing a root that is not
    /// absolute or that escapes the filesystem root when normalized.
    ///
    /// # Errors
    ///
    /// Returns [`PolicyError::InvalidWorkspaceRoot`] for a relative root, or a
    /// root whose `..` components climb above the filesystem root.
    pub fn try_new(workspace_root: impl Into<PathBuf>) -> Result<Self, PolicyError> {
        let requested = workspace_root.into();
        let normalized = Self::checked_root(&requested)?;
        Ok(Self::with_root(normalized))
    }

    /// The normalized root, or the reason it is unusable.
    fn checked_root(requested: &Path) -> Result<PathBuf, PolicyError> {
        let normalized = normalize_lexical(requested).ok_or(PolicyError::InvalidWorkspaceRoot)?;
        if normalized.is_absolute() {
            Ok(normalized)
        } else {
            Err(PolicyError::InvalidWorkspaceRoot)
        }
    }

    fn with_root(workspace_root: PathBuf) -> Self {
        Self {
            workspace_root,
            workspace_root_valid: true,
            granted_external_paths: Vec::new(),
            approved_package_sources: Vec::new(),
        }
    }

    /// Adds an explicit external-directory grant.
    #[must_use]
    pub fn with_granted_external_path(mut self, path: impl Into<PathBuf>) -> Self {
        let requested = path.into();
        self.granted_external_paths
            .push(normalize_lexical(&requested).unwrap_or(requested));
        self
    }

    /// Adds an approved Android dependency source (a host name).
    #[must_use]
    pub fn with_approved_package_source(mut self, source: impl Into<String>) -> Self {
        self.approved_package_sources.push(source.into());
        self
    }

    /// The normalized workspace root.
    #[must_use]
    pub fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }

    /// Evaluates a request and returns the deterministic decision.
    #[must_use]
    pub fn evaluate(&self, request: &PolicyRequest) -> PolicyDecision {
        let risk_class = effective_risk(request);
        if !self.workspace_root_valid {
            return PolicyDecision {
                outcome: PolicyOutcome::Deny,
                reason: "the engine was created with a workspace root that is not absolute \
                         or escapes the filesystem root; every request is denied"
                    .to_owned(),
                risk_class,
                matched_rule: "workspace.invalid",
            };
        }
        let mut candidates = Vec::new();
        self.sandbox_candidates(request, &mut candidates);
        self.path_candidates(request, &mut candidates);
        self.command_candidates(request, &mut candidates);
        self.network_candidates(request, &mut candidates);

        let mut chosen: Option<&Candidate> = None;
        for candidate in &candidates {
            if chosen.is_none_or(|best| precedence(candidate.outcome) > precedence(best.outcome)) {
                chosen = Some(candidate);
            }
        }

        let decision = match chosen {
            Some(candidate) => PolicyDecision {
                outcome: candidate.outcome,
                reason: candidate.reason.clone(),
                risk_class,
                matched_rule: candidate.rule,
            },
            None => PolicyDecision {
                outcome: PolicyOutcome::Deny,
                reason: "no rule allowed the request; the default is deny".to_owned(),
                risk_class,
                matched_rule: "default.deny",
            },
        };
        apply_risk_floor(decision, request.sandbox_profile, risk_class)
    }

    fn sandbox_candidates(&self, request: &PolicyRequest, out: &mut Vec<Candidate>) {
        if request.sandbox_profile != SandboxProfile::ReviewOnly {
            return;
        }
        if request.operation == OperationKind::WriteFile {
            out.push(Candidate::deny(
                "sandbox.review_only_write",
                "the ReviewOnly sandbox profile has no write access",
            ));
        }
        if request.operation == OperationKind::ExecuteCommand {
            out.push(Candidate::deny(
                "sandbox.review_only_execute",
                "the ReviewOnly sandbox profile has no arbitrary process execution",
            ));
        }
    }

    fn path_candidates(&self, request: &PolicyRequest, out: &mut Vec<Candidate>) {
        if matches!(
            request.operation,
            OperationKind::ReadFile | OperationKind::WriteFile
        ) && request.path.is_none()
        {
            out.push(Candidate::deny(
                "path.missing",
                "the file operation requires a path",
            ));
            return;
        }
        let Some(path) = &request.path else {
            return;
        };
        let absolute = if path.is_absolute() {
            path.clone()
        } else {
            self.workspace_root.join(path)
        };
        let Some(normalized) = normalize_lexical(&absolute) else {
            out.push(Candidate::deny(
                "path.invalid",
                "the path escapes the filesystem root",
            ));
            return;
        };

        // The physical form follows every link that already exists on disk, so
        // a junction or symbolic link inside the workspace cannot smuggle
        // access to a path outside it. With no operating-system filesystem
        // sandbox, this engine is the only containment layer, so a path that
        // cannot be inspected is denied rather than trusted.
        let physical = resolve_physical(&absolute);
        let resolved = match &physical {
            PhysicalPath::Resolved(path) => Some(path.as_path()),
            PhysicalPath::NothingExists => None,
            PhysicalPath::Unresolvable => {
                out.push(Candidate::deny(
                    "path.invalid",
                    "the path could not be inspected on disk",
                ));
                return;
            }
        };

        // Check protection on both the declared path and the path a link
        // actually reaches, so a link to a credential directory stays denied.
        if is_protected_path(&normalized) || resolved.is_some_and(is_protected_path) {
            out.push(Candidate::deny(
                "path.protected",
                format!(
                    "{} is a protected credential, secret, or keychain path",
                    normalized.display()
                ),
            ));
            return;
        }

        match containment(&absolute, &self.workspace_root) {
            Containment::Unresolvable => {
                out.push(Candidate::deny(
                    "path.invalid",
                    "the path could not be compared with the workspace root",
                ));
                return;
            }
            Containment::Inside => {
                if request.sandbox_profile == SandboxProfile::DisposableIsolated {
                    out.push(Candidate::deny(
                        "sandbox.disposable_workspace",
                        "the DisposableIsolated sandbox profile has no access to the durable workspace",
                    ));
                } else if request.operation == OperationKind::WriteFile {
                    out.push(Candidate::allow(
                        "path.workspace_write",
                        format!("{} is inside the approved workspace", normalized.display()),
                    ));
                } else {
                    out.push(Candidate::allow(
                        "path.workspace_read",
                        format!("{} is inside the approved workspace", normalized.display()),
                    ));
                }
                return;
            }
            Containment::Outside => {}
        }

        if is_personal_directory(&normalized) || resolved.is_some_and(is_personal_directory) {
            out.push(Candidate::deny(
                "path.personal_directory",
                format!(
                    "{} is a personal directory; external access requires a non-personal grant",
                    normalized.display()
                ),
            ));
            return;
        }

        if self
            .granted_external_paths
            .iter()
            .any(|grant| containment(&absolute, grant) == Containment::Inside)
        {
            // A disposable environment is destroyed after use and holds no
            // durable host state, so an external grant cannot widen it.
            if request.sandbox_profile == SandboxProfile::DisposableIsolated {
                out.push(Candidate::deny(
                    "sandbox.disposable_external",
                    "the DisposableIsolated sandbox profile has no access to host state outside its isolated environment",
                ));
                return;
            }
            out.push(Candidate::allow(
                "path.granted_external",
                format!(
                    "{} is inside an explicitly granted external directory",
                    normalized.display()
                ),
            ));
            return;
        }

        out.push(Candidate::deny(
            "path.outside_workspace",
            format!(
                "{} is outside the workspace and has no explicit grant",
                normalized.display()
            ),
        ));
    }

    fn command_candidates(&self, request: &PolicyRequest, out: &mut Vec<Candidate>) {
        if request.operation != OperationKind::ExecuteCommand {
            return;
        }
        let Some(command) = request.command.as_deref() else {
            out.push(Candidate::deny(
                "command.missing",
                "the command operation requires a command",
            ));
            return;
        };
        // The disposable profile has no access to the durable workspace or to
        // external grants, whether the path is requested directly or named
        // inside a command. Its commands still resolve relative to the
        // workspace, but no host root is admitted for an absolute path.
        let host_roots: Vec<&Path> =
            if request.sandbox_profile == SandboxProfile::DisposableIsolated {
                Vec::new()
            } else {
                std::iter::once(self.workspace_root.as_path())
                    .chain(self.granted_external_paths.iter().map(PathBuf::as_path))
                    .collect()
            };
        match validate_command(command, &self.workspace_root, &host_roots) {
            Ok(()) => out.push(Candidate::allow(
                "command.validated",
                "the command is inside the approved roots and has no chaining or traversal",
            )),
            Err(violation) => out.push(Candidate::deny(violation.rule_id(), violation.reason())),
        }
    }

    fn network_candidates(&self, request: &PolicyRequest, out: &mut Vec<Candidate>) {
        // Network policy governs network requests only: a category carried by
        // any other operation is not a field of that operation and must not
        // change its decision.
        if request.operation != OperationKind::NetworkRequest {
            return;
        }
        let Some(category) = request.network_category else {
            out.push(Candidate::deny(
                "network.unclassifiable",
                "the network request did not classify into exactly one category",
            ));
            return;
        };

        match request.sandbox_profile {
            SandboxProfile::HighRiskRestrictedProcess
            | SandboxProfile::DisposableIsolated
            | SandboxProfile::ReviewOnly => out.push(Candidate::deny(
                "sandbox.network_denied",
                format!(
                    "the {} sandbox profile denies network access",
                    request.sandbox_profile
                ),
            )),
            SandboxProfile::TrustedLocal | SandboxProfile::RestrictedProcess => match category {
                NetworkCategory::ProviderTraffic => out.push(Candidate::allow(
                    "network.provider",
                    "provider traffic is allowed",
                )),
                NetworkCategory::PackageManagerTraffic => {
                    let approved =
                        request
                            .network_destination
                            .as_deref()
                            .is_some_and(|destination| {
                                self.approved_package_sources
                                    .iter()
                                    .any(|source| source.eq_ignore_ascii_case(destination))
                            });
                    if approved {
                        out.push(Candidate::allow(
                                "network.package_manager_approved",
                                "the package-manager destination is an approved Android dependency source",
                            ));
                    } else {
                        out.push(Candidate::deny(
                                "network.package_manager_unapproved",
                                "the package-manager destination is not an approved Android dependency source",
                            ));
                    }
                }
                NetworkCategory::AndroidRuntimeTraffic => out.push(Candidate::deny(
                    "network.android_runtime_denied",
                    "Android runtime traffic is denied by the autonomous policy",
                )),
                NetworkCategory::EmulatorTraffic => out.push(Candidate::deny(
                    "network.emulator_denied",
                    "emulator traffic is denied by the autonomous policy",
                )),
                NetworkCategory::ExternalToolTraffic => out.push(Candidate::deny(
                    "network.external_tool_denied",
                    "external-tool traffic is denied by the autonomous policy",
                )),
            },
        }
    }
}

/// The effective risk class: the larger of the declared class and the
/// engine's own classification, so a caller cannot understate risk.
fn effective_risk(request: &PolicyRequest) -> RiskClass {
    classify_risk(request).max(request.risk_class)
}

/// The `RiskClassifier` sub-module of `PolicyAuthority` (technical
/// architecture §44.3.1, §57.12): it assigns the risk class before the
/// allow/ask/deny decision and never makes that decision.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RiskClassifier;

impl RiskClassifier {
    /// Creates the classifier.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The deterministic risk class of `request`.
    #[must_use]
    pub fn classify(&self, request: &PolicyRequest) -> RiskClass {
        classify_risk(request)
    }
}

/// Deterministically classifies a request into a risk class (technical
/// architecture §44.3.1). The classifier never makes the allow/ask/deny
/// decision.
#[must_use]
pub fn classify_risk(request: &PolicyRequest) -> RiskClass {
    match request.operation {
        OperationKind::ReadFile => RiskClass::ROUTINE,
        OperationKind::WriteFile => RiskClass::REVIEWABLE,
        OperationKind::NetworkRequest => RiskClass::REVIEWABLE,
        OperationKind::ExecuteCommand => {
            if request
                .command
                .as_deref()
                .is_some_and(is_destructive_command)
            {
                RiskClass::HARD_GATED
            } else {
                RiskClass::REVIEWABLE
            }
        }
    }
}

fn is_destructive_command(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    DESTRUCTIVE_FRAGMENTS
        .iter()
        .any(|fragment| lower.contains(fragment))
}

/// Raises the decision floor for privileged and hard-gated actions. A deny is
/// never lowered.
fn apply_risk_floor(
    decision: PolicyDecision,
    profile: SandboxProfile,
    risk_class: RiskClass,
) -> PolicyDecision {
    match risk_class {
        RiskClass::HARD_GATED if decision.outcome != PolicyOutcome::Deny => {
            if profile == SandboxProfile::TrustedLocal {
                PolicyDecision {
                    outcome: PolicyOutcome::Ask,
                    reason: format!(
                        "{}; a HARD_GATED action requires explicit approval",
                        decision.reason
                    ),
                    risk_class,
                    matched_rule: "risk.hard_gated_approval",
                }
            } else {
                PolicyDecision {
                    outcome: PolicyOutcome::Deny,
                    reason: format!(
                        "{}; a HARD_GATED action is denied outside a trusted local session",
                        decision.reason
                    ),
                    risk_class,
                    matched_rule: "risk.hard_gated_denied",
                }
            }
        }
        RiskClass::PRIVILEGED if decision.outcome == PolicyOutcome::Allow => PolicyDecision {
            outcome: PolicyOutcome::Ask,
            reason: format!("{}; a PRIVILEGED action requires approval", decision.reason),
            risk_class,
            matched_rule: "risk.privileged_approval",
        },
        _ => decision,
    }
}

#[cfg(test)]
mod tests {
    use super::{PolicyEngine, classify_risk};
    use crate::PolicyOutcome;
    use crate::network::NetworkCategory;
    use crate::request::PolicyRequest;
    use crate::risk::RiskClass;
    use crate::sandbox::SandboxProfile;
    use std::path::PathBuf;

    fn engine() -> PolicyEngine {
        PolicyEngine::new(r"C:\Nirman\sid\p")
    }

    #[test]
    fn workspace_reads_and_writes_are_allowed() {
        let read = engine().evaluate(&PolicyRequest::read_file(r"C:\Nirman\sid\p\app\Main.kt"));
        assert_eq!(read.outcome, PolicyOutcome::Allow);
        assert_eq!(read.matched_rule, "path.workspace_read");

        let write = engine().evaluate(&PolicyRequest::write_file(r"C:\Nirman\sid\p\app\Main.kt"));
        assert_eq!(write.outcome, PolicyOutcome::Allow);
        assert_eq!(write.matched_rule, "path.workspace_write");
    }

    #[test]
    fn writes_outside_the_workspace_are_denied() {
        let decision =
            engine().evaluate(&PolicyRequest::write_file(r"C:\Windows\System32\evil.dll"));
        assert_eq!(decision.outcome, PolicyOutcome::Deny);
        assert_eq!(decision.matched_rule, "path.outside_workspace");
    }

    #[test]
    fn protected_paths_are_denied_even_inside_the_workspace() {
        let decision = engine().evaluate(&PolicyRequest::read_file(r"C:\Nirman\sid\p\.env"));
        assert_eq!(decision.outcome, PolicyOutcome::Deny);
        assert_eq!(decision.matched_rule, "path.protected");
    }

    #[test]
    fn granted_external_directories_are_allowed() {
        let engine = engine().with_granted_external_path(r"D:\approved");
        let decision = engine.evaluate(&PolicyRequest::read_file(r"D:\approved\input.txt"));
        assert_eq!(decision.outcome, PolicyOutcome::Allow);
        assert_eq!(decision.matched_rule, "path.granted_external");
    }

    #[test]
    fn personal_directories_are_denied_even_when_granted() {
        let engine = engine().with_granted_external_path(r"C:\Users\pavan\Documents");
        let decision = engine.evaluate(&PolicyRequest::read_file(
            r"C:\Users\pavan\Documents\notes.txt",
        ));
        assert_eq!(decision.outcome, PolicyOutcome::Deny);
        assert_eq!(decision.matched_rule, "path.personal_directory");
    }

    #[test]
    fn traversal_is_denied_by_the_command_rule() {
        let decision = engine().evaluate(&PolicyRequest::execute("cat ../secret"));
        assert_eq!(decision.outcome, PolicyOutcome::Deny);
        assert_eq!(decision.matched_rule, "command.path_traversal");
    }

    #[test]
    fn shell_chaining_is_denied_by_the_command_rule() {
        let decision = engine().evaluate(&PolicyRequest::execute("cargo test; rm -rf ."));
        assert_eq!(decision.outcome, PolicyOutcome::Deny);
        assert_eq!(decision.matched_rule, "command.shell_chaining");
    }

    #[test]
    fn deny_precedence_beats_a_matching_allow() {
        // The command contains an ordinary token and a chaining operator: the
        // command rule denies even though the operation is inside the
        // workspace.
        let decision = engine().evaluate(&PolicyRequest::execute("cargo test && echo done"));
        assert_eq!(decision.outcome, PolicyOutcome::Deny);
        assert_eq!(decision.matched_rule, "command.shell_chaining");
    }

    #[test]
    fn default_network_policy() {
        let engine = engine();
        assert_eq!(
            engine
                .evaluate(&PolicyRequest::network(NetworkCategory::ProviderTraffic))
                .outcome,
            PolicyOutcome::Allow
        );
        assert_eq!(
            engine
                .evaluate(&PolicyRequest::network(
                    NetworkCategory::ExternalToolTraffic
                ))
                .outcome,
            PolicyOutcome::Deny
        );
        assert_eq!(
            engine
                .evaluate(&PolicyRequest::network(
                    NetworkCategory::AndroidRuntimeTraffic
                ))
                .outcome,
            PolicyOutcome::Deny
        );
        assert_eq!(
            engine
                .evaluate(&PolicyRequest::network(NetworkCategory::EmulatorTraffic))
                .outcome,
            PolicyOutcome::Deny
        );
    }

    #[test]
    fn package_manager_traffic_requires_an_approved_source() {
        let request = PolicyRequest::network(NetworkCategory::PackageManagerTraffic)
            .with_network_destination("repo.maven.apache.org");
        let unapproved = engine().evaluate(&request);
        assert_eq!(unapproved.outcome, PolicyOutcome::Deny);
        assert_eq!(
            unapproved.matched_rule,
            "network.package_manager_unapproved"
        );

        let approved = engine()
            .with_approved_package_source("repo.maven.apache.org")
            .evaluate(&request);
        assert_eq!(approved.outcome, PolicyOutcome::Allow);
        assert_eq!(approved.matched_rule, "network.package_manager_approved");
    }

    #[test]
    fn unclassifiable_network_requests_are_denied() {
        let request = PolicyRequest {
            network_category: None,
            ..PolicyRequest::network(NetworkCategory::ProviderTraffic)
        };
        let decision = engine().evaluate(&request);
        assert_eq!(decision.outcome, PolicyOutcome::Deny);
        assert_eq!(decision.matched_rule, "network.unclassifiable");
    }

    #[test]
    fn high_risk_profile_denies_all_network_access() {
        let request = PolicyRequest::network(NetworkCategory::ProviderTraffic)
            .with_sandbox_profile(SandboxProfile::HighRiskRestrictedProcess);
        let decision = engine().evaluate(&request);
        assert_eq!(decision.outcome, PolicyOutcome::Deny);
        assert_eq!(decision.matched_rule, "sandbox.network_denied");
    }

    #[test]
    fn review_only_refuses_writes_and_commands() {
        let write = PolicyRequest::write_file(r"C:\Nirman\sid\p\a.txt")
            .with_sandbox_profile(SandboxProfile::ReviewOnly);
        assert_eq!(
            engine().evaluate(&write).matched_rule,
            "sandbox.review_only_write"
        );

        let command =
            PolicyRequest::execute("cargo test").with_sandbox_profile(SandboxProfile::ReviewOnly);
        assert_eq!(
            engine().evaluate(&command).matched_rule,
            "sandbox.review_only_execute"
        );
    }

    #[test]
    fn disposable_profile_has_no_durable_workspace_access() {
        let request = PolicyRequest::read_file(r"C:\Nirman\sid\p\a.txt")
            .with_sandbox_profile(SandboxProfile::DisposableIsolated);
        assert_eq!(
            engine().evaluate(&request).matched_rule,
            "sandbox.disposable_workspace"
        );
    }

    #[test]
    fn disposable_profile_cannot_use_an_external_grant() {
        let engine = engine().with_granted_external_path(r"D:\approved");
        let request = PolicyRequest::read_file(r"D:\approved\input.txt")
            .with_sandbox_profile(SandboxProfile::DisposableIsolated);
        let decision = engine.evaluate(&request);
        assert_eq!(decision.outcome, PolicyOutcome::Deny);
        assert_eq!(decision.matched_rule, "sandbox.disposable_external");

        // The same grant still applies to an ordinary profile.
        let ordinary = engine.evaluate(&PolicyRequest::read_file(r"D:\approved\input.txt"));
        assert_eq!(ordinary.matched_rule, "path.granted_external");
    }

    #[test]
    fn disposable_profile_cannot_reach_a_grant_through_a_command() {
        let engine = engine().with_granted_external_path(r"D:\approved");
        let request = PolicyRequest::execute(r"type D:\approved\input.txt")
            .with_sandbox_profile(SandboxProfile::DisposableIsolated);
        let decision = engine.evaluate(&request);
        assert_eq!(decision.outcome, PolicyOutcome::Deny);
        assert_eq!(decision.matched_rule, "command.path_outside_approved_roots");

        // The grant authorizes the same command under an ordinary profile.
        let ordinary = engine.evaluate(&PolicyRequest::execute(r"type D:\approved\input.txt"));
        assert_eq!(ordinary.matched_rule, "command.validated");
    }

    #[test]
    fn disposable_profile_cannot_name_the_durable_workspace_in_a_command() {
        let request = PolicyRequest::execute(r"type C:\Nirman\sid\p\a.txt")
            .with_sandbox_profile(SandboxProfile::DisposableIsolated);
        let decision = engine().evaluate(&request);
        assert_eq!(decision.outcome, PolicyOutcome::Deny);
        assert_eq!(decision.matched_rule, "command.path_outside_approved_roots");

        // The direct read of the same file is denied by the profile rule.
        let read = PolicyRequest::read_file(r"C:\Nirman\sid\p\a.txt")
            .with_sandbox_profile(SandboxProfile::DisposableIsolated);
        assert_eq!(
            engine().evaluate(&read).matched_rule,
            "sandbox.disposable_workspace"
        );

        // A relative command still runs in the disposable environment's own
        // working directory.
        let relative = PolicyRequest::execute("./gradlew assembleDebug")
            .with_sandbox_profile(SandboxProfile::DisposableIsolated);
        assert_eq!(
            engine().evaluate(&relative).matched_rule,
            "command.validated"
        );
    }

    #[test]
    fn personal_directories_are_refused_for_commands_even_inside_a_grant() {
        let engine = engine().with_granted_external_path(r"C:\Users\pavan");
        let command = engine.evaluate(&PolicyRequest::execute(
            r"type C:\Users\pavan\Documents\notes.txt",
        ));
        assert_eq!(command.outcome, PolicyOutcome::Deny);
        assert_eq!(command.matched_rule, "command.personal_directory");

        let read = engine.evaluate(&PolicyRequest::read_file(
            r"C:\Users\pavan\Documents\notes.txt",
        ));
        assert_eq!(read.outcome, PolicyOutcome::Deny);
        assert_eq!(read.matched_rule, "path.personal_directory");
    }

    #[test]
    fn network_policy_applies_only_to_network_operations() {
        // A category carried by a read is not a field of that operation: the
        // path decides, and an unrelated category cannot deny or allow it.
        let request = PolicyRequest::read_file(r"C:\Nirman\sid\p\a.txt")
            .with_network_category(NetworkCategory::ExternalToolTraffic);
        let decision = engine().evaluate(&request);
        assert_eq!(decision.outcome, PolicyOutcome::Allow);
        assert_eq!(decision.matched_rule, "path.workspace_read");

        // A network request still requires exactly one category.
        let request = PolicyRequest {
            network_category: None,
            ..PolicyRequest::network(NetworkCategory::ProviderTraffic)
        };
        assert_eq!(
            engine().evaluate(&request).matched_rule,
            "network.unclassifiable"
        );
    }

    #[test]
    fn protected_paths_are_refused_for_executed_commands() {
        // The exact confirmed gap: a grant on the home directory must not
        // authorize reading the SSH private key through a command.
        let engine = engine().with_granted_external_path(r"C:\Users\pavan");
        let decision = engine.evaluate(&PolicyRequest::execute(r"type C:\Users\pavan\.ssh\id_rsa"));
        assert_eq!(decision.outcome, PolicyOutcome::Deny);
        assert_eq!(decision.matched_rule, "command.protected_path");
    }

    #[test]
    fn a_relative_workspace_root_is_refused() {
        assert!(matches!(
            PolicyEngine::try_new("relative/ws"),
            Err(crate::PolicyError::InvalidWorkspaceRoot)
        ));
        assert!(matches!(
            PolicyEngine::try_new(r"C:\..\..\secret"),
            Err(crate::PolicyError::InvalidWorkspaceRoot)
        ));
        assert!(PolicyEngine::try_new(r"C:\Nirman\sid\p").is_ok());
    }

    #[test]
    fn an_invalid_workspace_root_denies_every_request() {
        for root in ["relative/ws", r"C:\..\..\secret"] {
            let engine = PolicyEngine::new(root);
            let read = engine.evaluate(&PolicyRequest::read_file("a.txt"));
            assert_eq!(read.outcome, PolicyOutcome::Deny, "root: {root}");
            assert_eq!(read.matched_rule, "workspace.invalid", "root: {root}");
            let network =
                engine.evaluate(&PolicyRequest::network(NetworkCategory::ProviderTraffic));
            assert_eq!(network.outcome, PolicyOutcome::Deny, "root: {root}");
            assert_eq!(network.matched_rule, "workspace.invalid", "root: {root}");
        }
    }

    #[test]
    fn hard_gated_actions_are_denied_outside_trusted_local() {
        let request = PolicyRequest::execute("git push origin main");
        let decision = engine().evaluate(&request);
        assert_eq!(decision.outcome, PolicyOutcome::Deny);
        assert_eq!(decision.risk_class, RiskClass::HARD_GATED);
        assert_eq!(decision.matched_rule, "risk.hard_gated_denied");
    }

    #[test]
    fn hard_gated_actions_ask_in_trusted_local() {
        let request = PolicyRequest::execute("git push origin main")
            .with_sandbox_profile(SandboxProfile::TrustedLocal);
        let decision = engine().evaluate(&request);
        assert_eq!(decision.outcome, PolicyOutcome::Ask);
        assert_eq!(decision.matched_rule, "risk.hard_gated_approval");
    }

    #[test]
    fn privileged_actions_ask() {
        let request = PolicyRequest::write_file(r"C:\Nirman\sid\p\a.txt")
            .with_risk_class(RiskClass::PRIVILEGED);
        let decision = engine().evaluate(&request);
        assert_eq!(decision.outcome, PolicyOutcome::Ask);
        assert_eq!(decision.matched_rule, "risk.privileged_approval");
    }

    #[test]
    fn declared_risk_cannot_understate_classification() {
        let request = PolicyRequest::execute("rm -rf build").with_risk_class(RiskClass::ROUTINE);
        let decision = engine().evaluate(&request);
        assert_eq!(decision.risk_class, RiskClass::HARD_GATED);
    }

    #[test]
    fn missing_command_is_denied() {
        let request = PolicyRequest {
            command: None,
            ..PolicyRequest::execute("cargo test")
        };
        assert_eq!(engine().evaluate(&request).matched_rule, "command.missing");
    }

    #[test]
    fn worker_role_cannot_change_a_deny() {
        for role in ["Primary Orchestrator", "Security Worker", "Release Worker"] {
            let request =
                PolicyRequest::read_file(r"C:\Users\pavan\.ssh\id_rsa").with_worker_role(role);
            let decision = engine().evaluate(&request);
            assert_eq!(decision.outcome, PolicyOutcome::Deny, "role {role}");
            assert_eq!(decision.matched_rule, "path.protected");
        }
    }

    #[test]
    fn classify_risk_is_deterministic() {
        assert_eq!(
            classify_risk(&PolicyRequest::read_file("a")),
            RiskClass::ROUTINE
        );
        assert_eq!(
            classify_risk(&PolicyRequest::write_file("a")),
            RiskClass::REVIEWABLE
        );
        assert_eq!(
            classify_risk(&PolicyRequest::execute("rm -rf .")),
            RiskClass::HARD_GATED
        );
        assert_eq!(
            classify_risk(&PolicyRequest::execute("cargo test")),
            RiskClass::REVIEWABLE
        );
    }

    #[test]
    fn workspace_root_is_normalized() {
        let engine = PolicyEngine::new(r"C:\Nirman\sid\p\app\..");
        assert_eq!(engine.workspace_root(), PathBuf::from(r"C:\Nirman\sid\p"));
    }

    /// Creates a directory junction with `mklink /J`. Junctions need no
    /// administrator privilege, but an environment may still forbid them; the
    /// caller skips the test when this returns `false`.
    #[cfg(windows)]
    fn create_junction(link: &std::path::Path, target: &std::path::Path) -> bool {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .status()
            .is_ok_and(|status| status.success())
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_inside_the_workspace_cannot_escape_it() {
        use std::fs;

        let unique = format!(
            "nirman-policy-engine-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos())
        );
        let tree = std::env::temp_dir().join(unique);
        let workspace = tree.join("ws");
        let outside = tree.join("outside");
        fs::create_dir_all(&workspace).expect("create workspace");
        fs::create_dir_all(&outside).expect("create outside");

        let link = workspace.join("link");
        if !create_junction(&link, &outside) {
            // The environment forbids junctions; the injected-resolution
            // tests in `path` cover the same logic.
            let _ = fs::remove_dir_all(&tree);
            return;
        }

        let engine = PolicyEngine::new(workspace.clone());
        let escaped = engine.evaluate(&PolicyRequest::read_file(link.join("secret.txt")));
        assert_eq!(escaped.outcome, PolicyOutcome::Deny);
        assert_eq!(escaped.matched_rule, "path.outside_workspace");

        // A junction that stays inside the workspace is still allowed.
        let inner = workspace.join("inner");
        fs::create_dir_all(&inner).expect("create inner");
        let inner_link = workspace.join("inner_link");
        if create_junction(&inner_link, &inner) {
            let contained = engine.evaluate(&PolicyRequest::read_file(inner_link.join("file.txt")));
            assert_eq!(contained.outcome, PolicyOutcome::Allow);
            assert_eq!(contained.matched_rule, "path.workspace_read");
            let _ = fs::remove_dir(&inner_link);
        }

        let _ = fs::remove_dir(&link);
        let _ = fs::remove_dir_all(&tree);
    }
}
