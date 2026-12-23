//! The request and decision records evaluated by [`PolicyEngine`](crate::PolicyEngine).

use crate::PolicyOutcome;
use crate::network::NetworkCategory;
use crate::risk::RiskClass;
use crate::sandbox::SandboxProfile;
use std::path::PathBuf;

/// The kind of operation a request asks the policy to authorize.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OperationKind {
    /// Read a file.
    ReadFile,
    /// Write, create, or delete a file.
    WriteFile,
    /// Execute a command.
    ExecuteCommand,
    /// Make a network request.
    NetworkRequest,
}

impl OperationKind {
    /// The stable operation name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadFile => "ReadFile",
            Self::WriteFile => "WriteFile",
            Self::ExecuteCommand => "ExecuteCommand",
            Self::NetworkRequest => "NetworkRequest",
        }
    }
}

/// A proposed operation submitted to the policy authority.
///
/// The risk class and sandbox profile are declared by the caller, but the
/// engine never trusts them to understate risk: it raises the effective risk
/// class to at least its own deterministic classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyRequest {
    /// What kind of operation is proposed.
    pub operation: OperationKind,
    /// The file path, for file operations.
    pub path: Option<PathBuf>,
    /// The command line, for command execution.
    pub command: Option<String>,
    /// The network category, for network requests. Exactly one category must
    /// be supplied for a network request.
    pub network_category: Option<NetworkCategory>,
    /// The network destination (host or endpoint), used for allowlist checks.
    pub network_destination: Option<String>,
    /// The canonical worker-role label of the requesting worker (build spec
    /// §22.1). Informational: no worker role can override a deny rule.
    pub worker_role: String,
    /// The declared risk class.
    pub risk_class: RiskClass,
    /// The sandbox profile in effect. The control plane supplies it from the
    /// session's lease; it is not a worker-settable capability, and a worker
    /// may never move it to a less restrictive profile
    /// ([`SandboxProfile::weaken`]).
    pub sandbox_profile: SandboxProfile,
}

impl Default for PolicyRequest {
    fn default() -> Self {
        Self {
            operation: OperationKind::ReadFile,
            path: None,
            command: None,
            network_category: None,
            network_destination: None,
            worker_role: String::new(),
            risk_class: RiskClass::ROUTINE,
            sandbox_profile: SandboxProfile::AUTONOMOUS_DEFAULT,
        }
    }
}

impl PolicyRequest {
    /// A file read.
    #[must_use]
    pub fn read_file(path: impl Into<PathBuf>) -> Self {
        Self {
            operation: OperationKind::ReadFile,
            path: Some(path.into()),
            ..Self::default()
        }
    }

    /// A file write.
    #[must_use]
    pub fn write_file(path: impl Into<PathBuf>) -> Self {
        Self {
            operation: OperationKind::WriteFile,
            path: Some(path.into()),
            ..Self::default()
        }
    }

    /// A command execution.
    #[must_use]
    pub fn execute(command: impl Into<String>) -> Self {
        Self {
            operation: OperationKind::ExecuteCommand,
            command: Some(command.into()),
            ..Self::default()
        }
    }

    /// A network request in the given category.
    #[must_use]
    pub fn network(category: NetworkCategory) -> Self {
        Self {
            operation: OperationKind::NetworkRequest,
            network_category: Some(category),
            ..Self::default()
        }
    }

    /// Sets the path.
    #[must_use]
    pub fn with_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Sets the command.
    #[must_use]
    pub fn with_command(mut self, command: impl Into<String>) -> Self {
        self.command = Some(command.into());
        self
    }

    /// Sets the network category.
    #[must_use]
    pub fn with_network_category(mut self, category: NetworkCategory) -> Self {
        self.network_category = Some(category);
        self
    }

    /// Sets the network destination.
    #[must_use]
    pub fn with_network_destination(mut self, destination: impl Into<String>) -> Self {
        self.network_destination = Some(destination.into());
        self
    }

    /// Sets the worker role.
    #[must_use]
    pub fn with_worker_role(mut self, role: impl Into<String>) -> Self {
        self.worker_role = role.into();
        self
    }

    /// Sets the declared risk class.
    #[must_use]
    pub fn with_risk_class(mut self, risk_class: RiskClass) -> Self {
        self.risk_class = risk_class;
        self
    }

    /// Sets the sandbox profile.
    #[must_use]
    pub fn with_sandbox_profile(mut self, profile: SandboxProfile) -> Self {
        self.sandbox_profile = profile;
        self
    }
}

/// The policy authority's answer to a [`PolicyRequest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyDecision {
    /// The three-outcome decision.
    pub outcome: PolicyOutcome,
    /// Why the decision was reached.
    pub reason: String,
    /// The effective risk class used for the decision.
    pub risk_class: RiskClass,
    /// The stable identifier of the winning rule.
    pub matched_rule: &'static str,
}

impl PolicyDecision {
    /// Whether the operation is allowed.
    #[must_use]
    pub fn is_allowed(&self) -> bool {
        self.outcome == PolicyOutcome::Allow
    }

    /// Whether the operation is denied.
    #[must_use]
    pub fn is_denied(&self) -> bool {
        self.outcome == PolicyOutcome::Deny
    }
}

#[cfg(test)]
mod tests {
    use super::{OperationKind, PolicyRequest};
    use crate::network::NetworkCategory;
    use crate::risk::RiskClass;
    use crate::sandbox::SandboxProfile;

    #[test]
    fn constructors_set_the_operation() {
        assert_eq!(
            PolicyRequest::read_file("a").operation,
            OperationKind::ReadFile
        );
        assert_eq!(
            PolicyRequest::write_file("a").operation,
            OperationKind::WriteFile
        );
        assert_eq!(
            PolicyRequest::execute("cargo test").operation,
            OperationKind::ExecuteCommand
        );
        assert_eq!(
            PolicyRequest::network(NetworkCategory::ProviderTraffic).operation,
            OperationKind::NetworkRequest
        );
    }

    #[test]
    fn defaults_are_conservative() {
        let request = PolicyRequest::default();
        assert_eq!(request.risk_class, RiskClass::ROUTINE);
        assert_eq!(request.sandbox_profile, SandboxProfile::AUTONOMOUS_DEFAULT);
        assert!(request.path.is_none());
        assert!(request.command.is_none());
        assert!(request.network_category.is_none());
    }

    #[test]
    fn builders_set_fields() {
        let request = PolicyRequest::execute("cargo test")
            .with_worker_role("Test and QA Worker")
            .with_risk_class(RiskClass::REVIEWABLE)
            .with_sandbox_profile(SandboxProfile::ReviewOnly);
        assert_eq!(request.worker_role, "Test and QA Worker");
        assert_eq!(request.risk_class, RiskClass::REVIEWABLE);
        assert_eq!(request.sandbox_profile, SandboxProfile::ReviewOnly);
    }
}
