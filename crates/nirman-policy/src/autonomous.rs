//! The single Autonomous-build execution policy (build spec §23.3, §23.7;
//! technical architecture §16.2.1; ADR-226).
//!
//! There is exactly one policy and no mode selector, profile picker, or
//! autonomy level: `profile.execution` has exactly one instance
//! (technical architecture §16.2.2). Routine reversible actions inside the
//! approved workspace run without a prompt. Everything that crosses a policy
//! boundary is hard-gated: it never runs automatically, and its decision is
//! recorded on the affected requirement rather than pausing the goal.
//!
//! This module classifies the policy boundary only. The allow/ask/deny
//! decision for a concrete request remains [`PolicyEngine`](crate::PolicyEngine)'s,
//! and a boundary class never overrides an explicit deny.

use crate::PolicyOutcome;

/// The execution-profile namespace of the one policy
/// (technical architecture §16.2.2).
pub const EXECUTION_PROFILE_NAMESPACE: &str = "profile.execution";
/// The execution-profile ID prefix (technical architecture §16.2.2).
pub const EXECUTION_PROFILE_ID_PREFIX: &str = "exec-profile";

/// A class of action the Autonomous-build policy has to place.
///
/// The routine classes are the actions build spec §23.7 and technical
/// architecture §16.2.1 list as automatically executed inside the approved
/// workspace. The remaining classes are the boundaries those sections name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AutonomousActionClass {
    /// Ordinary editing, reading, and other reversible workspace work.
    RoutineWorkspaceAction,
    /// Installing a project dependency from an approved source.
    DependencyInstallation,
    /// A local commit inside the project repository.
    LocalCommit,
    /// Running a formatter.
    Formatting,
    /// Running tests.
    Testing,
    /// Running a build.
    Build,
    /// Restarting the Android preview.
    PreviewRestart,
    /// An authorized environment repair.
    EnvironmentRepair,
    /// Access to a directory outside the workspace.
    ExternalDirectoryAccess,
    /// Using a raw credential or secret.
    RawCredentialUse,
    /// A destructive command or operation.
    DestructiveCommand,
    /// Changing operating-system configuration.
    OperatingSystemChange,
    /// Pushing to a remote repository.
    RemotePush,
    /// Publishing an artifact.
    Publishing,
    /// Release signing.
    ReleaseSigning,
    /// Deploying an artifact to a destination.
    Deployment,
    /// Transmitting sensitive project data without approval.
    SensitiveDataTransmission,
    /// Installing a dependency that has not been verified as safe.
    RiskyDependencyInstallation,
    /// Accessing an external service.
    ExternalServiceAccess,
    /// Using a cloud model provider with project context.
    CloudProviderWithProjectContext,
    /// Access to an emulator that is not Nirman-managed.
    ExternalEmulatorAccess,
    /// Access to a protected credential, secret, or keychain path.
    ProtectedPathAccess,
}

impl AutonomousActionClass {
    /// Every class, in declaration order.
    pub const ALL: [Self; 22] = [
        Self::RoutineWorkspaceAction,
        Self::DependencyInstallation,
        Self::LocalCommit,
        Self::Formatting,
        Self::Testing,
        Self::Build,
        Self::PreviewRestart,
        Self::EnvironmentRepair,
        Self::ExternalDirectoryAccess,
        Self::RawCredentialUse,
        Self::DestructiveCommand,
        Self::OperatingSystemChange,
        Self::RemotePush,
        Self::Publishing,
        Self::ReleaseSigning,
        Self::Deployment,
        Self::SensitiveDataTransmission,
        Self::RiskyDependencyInstallation,
        Self::ExternalServiceAccess,
        Self::CloudProviderWithProjectContext,
        Self::ExternalEmulatorAccess,
        Self::ProtectedPathAccess,
    ];
}

/// Where the Autonomous-build policy places an action class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PolicyBoundary {
    /// Runs without an approval prompt.
    Automatic,
    /// Hard-gated: never automatic; requires an approval bound to the exact
    /// action, or a recorded requirement-level decision.
    ApprovalRequired,
    /// Refused by policy.
    Denied,
}

impl PolicyBoundary {
    /// Whether the class is a hard gate of any kind.
    #[must_use]
    pub const fn is_hard_gated(self) -> bool {
        matches!(self, Self::ApprovalRequired | Self::Denied)
    }

    /// Whether the class runs without an approval prompt.
    #[must_use]
    pub const fn runs_without_approval(self) -> bool {
        matches!(self, Self::Automatic)
    }

    /// The policy outcome this boundary requests.
    ///
    /// A boundary is a request, not a decision: the engine can still deny an
    /// action whose boundary would ask, because deny always wins.
    #[must_use]
    pub const fn requested_outcome(self) -> PolicyOutcome {
        match self {
            Self::Automatic => PolicyOutcome::Allow,
            Self::ApprovalRequired => PolicyOutcome::Ask,
            Self::Denied => PolicyOutcome::Deny,
        }
    }
}

/// The one Autonomous-build execution policy.
///
/// The only configuration is the project privacy policy that technical
/// architecture §16.2.1 and build spec §23.7 require before project context
/// may be sent to a cloud provider. It is configured once per project and is
/// not a mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AutonomousBuildPolicy {
    project_privacy_policy_configured: bool,
}

impl AutonomousBuildPolicy {
    /// The canonical policy name.
    pub const NAME: &'static str = "Autonomous-build";

    /// The only policy.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            project_privacy_policy_configured: false,
        }
    }

    /// Records that the project-level privacy policy was configured.
    #[must_use]
    pub const fn with_project_privacy_policy(mut self, configured: bool) -> Self {
        self.project_privacy_policy_configured = configured;
        self
    }

    /// Whether the project-level privacy policy is configured.
    #[must_use]
    pub const fn project_privacy_policy_configured(self) -> bool {
        self.project_privacy_policy_configured
    }

    /// The canonical policy name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        Self::NAME
    }

    /// The execution-profile namespace of this policy.
    #[must_use]
    pub const fn execution_profile_namespace(self) -> &'static str {
        EXECUTION_PROFILE_NAMESPACE
    }

    /// The boundary the policy places on `class`.
    #[must_use]
    pub const fn boundary(self, class: AutonomousActionClass) -> PolicyBoundary {
        match class {
            AutonomousActionClass::RoutineWorkspaceAction
            | AutonomousActionClass::DependencyInstallation
            | AutonomousActionClass::LocalCommit
            | AutonomousActionClass::Formatting
            | AutonomousActionClass::Testing
            | AutonomousActionClass::Build
            | AutonomousActionClass::PreviewRestart
            | AutonomousActionClass::EnvironmentRepair => PolicyBoundary::Automatic,

            AutonomousActionClass::ExternalDirectoryAccess
            | AutonomousActionClass::RawCredentialUse
            | AutonomousActionClass::OperatingSystemChange => PolicyBoundary::Denied,

            AutonomousActionClass::CloudProviderWithProjectContext => {
                if self.project_privacy_policy_configured {
                    PolicyBoundary::Automatic
                } else {
                    PolicyBoundary::ApprovalRequired
                }
            }

            AutonomousActionClass::DestructiveCommand
            | AutonomousActionClass::RemotePush
            | AutonomousActionClass::Publishing
            | AutonomousActionClass::ReleaseSigning
            | AutonomousActionClass::Deployment
            | AutonomousActionClass::SensitiveDataTransmission
            | AutonomousActionClass::RiskyDependencyInstallation
            | AutonomousActionClass::ExternalServiceAccess
            | AutonomousActionClass::ExternalEmulatorAccess
            | AutonomousActionClass::ProtectedPathAccess => PolicyBoundary::ApprovalRequired,
        }
    }

    /// Whether `class` runs without an approval prompt.
    #[must_use]
    pub const fn admits_without_approval(self, class: AutonomousActionClass) -> bool {
        self.boundary(class).runs_without_approval()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AutonomousActionClass, AutonomousBuildPolicy, EXECUTION_PROFILE_ID_PREFIX,
        EXECUTION_PROFILE_NAMESPACE, PolicyBoundary,
    };
    use crate::PolicyOutcome;

    #[test]
    fn there_is_one_named_policy_and_one_execution_profile() {
        let policy = AutonomousBuildPolicy::new();
        assert_eq!(policy.name(), "Autonomous-build");
        assert_eq!(policy.execution_profile_namespace(), "profile.execution");
        assert_eq!(EXECUTION_PROFILE_NAMESPACE, "profile.execution");
        assert_eq!(EXECUTION_PROFILE_ID_PREFIX, "exec-profile");
    }

    #[test]
    fn every_class_has_a_boundary() {
        assert_eq!(AutonomousActionClass::ALL.len(), 22);
        let policy = AutonomousBuildPolicy::new();
        for class in AutonomousActionClass::ALL {
            let boundary = policy.boundary(class);
            assert_eq!(
                boundary.runs_without_approval(),
                matches!(boundary, PolicyBoundary::Automatic),
                "{class:?}"
            );
        }
    }

    #[test]
    fn routine_workspace_actions_are_automatic() {
        let policy = AutonomousBuildPolicy::new();
        for class in [
            AutonomousActionClass::RoutineWorkspaceAction,
            AutonomousActionClass::DependencyInstallation,
            AutonomousActionClass::LocalCommit,
            AutonomousActionClass::Formatting,
            AutonomousActionClass::Testing,
            AutonomousActionClass::Build,
            AutonomousActionClass::PreviewRestart,
            AutonomousActionClass::EnvironmentRepair,
        ] {
            assert_eq!(
                policy.boundary(class),
                PolicyBoundary::Automatic,
                "{class:?}"
            );
            assert_eq!(
                policy.boundary(class).requested_outcome(),
                PolicyOutcome::Allow
            );
        }
    }

    #[test]
    fn deployment_signing_and_external_effects_are_hard_gated() {
        let policy = AutonomousBuildPolicy::new();
        for class in [
            AutonomousActionClass::DestructiveCommand,
            AutonomousActionClass::RemotePush,
            AutonomousActionClass::Publishing,
            AutonomousActionClass::ReleaseSigning,
            AutonomousActionClass::Deployment,
            AutonomousActionClass::SensitiveDataTransmission,
            AutonomousActionClass::RiskyDependencyInstallation,
            AutonomousActionClass::ExternalServiceAccess,
            AutonomousActionClass::ExternalEmulatorAccess,
            AutonomousActionClass::ProtectedPathAccess,
        ] {
            let boundary = policy.boundary(class);
            assert!(boundary.is_hard_gated(), "{class:?}");
            assert!(!policy.admits_without_approval(class), "{class:?}");
        }
    }

    #[test]
    fn external_directories_credentials_and_os_changes_are_denied() {
        let policy = AutonomousBuildPolicy::new();
        for class in [
            AutonomousActionClass::ExternalDirectoryAccess,
            AutonomousActionClass::RawCredentialUse,
            AutonomousActionClass::OperatingSystemChange,
        ] {
            assert_eq!(policy.boundary(class), PolicyBoundary::Denied, "{class:?}");
            assert_eq!(
                policy.boundary(class).requested_outcome(),
                PolicyOutcome::Deny
            );
        }
    }

    #[test]
    fn cloud_provider_context_waits_for_the_privacy_policy() {
        let unconfigured = AutonomousBuildPolicy::new();
        assert_eq!(
            unconfigured.boundary(AutonomousActionClass::CloudProviderWithProjectContext),
            PolicyBoundary::ApprovalRequired
        );
        let configured = unconfigured.with_project_privacy_policy(true);
        assert!(configured.project_privacy_policy_configured());
        assert_eq!(
            configured.boundary(AutonomousActionClass::CloudProviderWithProjectContext),
            PolicyBoundary::Automatic
        );
    }
}
