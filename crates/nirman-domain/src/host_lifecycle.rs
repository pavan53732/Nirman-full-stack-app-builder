//! Windows host lifecycle transitions for M34 (technical architecture §2,
//! §3 and the startup/recovery sections).
//!
//! The supervisor detects these transitions and writes them to the task event
//! ledger. After reboot, resume, or shutdown it reloads the durable checkpoint,
//! fences abandoned leases, reconciles descendants and unknown outcomes, and
//! resumes only eligible operations. This enum names the transitions; it
//! carries no recovery authority of its own.

token_enum! {
    /// The host lifecycle transitions the supervisor records.
    pub enum HostLifecycleTransition {
        /// The operating system booted.
        Boot => "boot",
        /// The user logged in.
        Login => "login",
        /// The host suspended.
        Suspend => "suspend",
        /// The host resumed.
        Resume => "resume",
        /// The host hibernated.
        Hibernate => "hibernate",
        /// The host is shutting down.
        Shutdown => "shutdown",
    }
}

impl HostLifecycleTransition {
    /// Whether this transition requires the supervisor's durable recovery
    /// path (checkpoint reload, lease fencing, descendant reconciliation,
    /// host/tool revalidation) before eligible work resumes.
    pub fn requires_recovery(self) -> bool {
        matches!(
            self,
            Self::Boot | Self::Resume | Self::Hibernate | Self::Shutdown
        )
    }

    /// Whether processes may have become stale across this transition.
    pub fn may_invalidate_processes(self) -> bool {
        matches!(
            self,
            Self::Suspend | Self::Hibernate | Self::Shutdown | Self::Boot
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_tokens_are_exact() {
        assert_eq!(HostLifecycleTransition::ALL.len(), 6);
        assert_eq!(HostLifecycleTransition::Suspend.as_str(), "suspend");
        assert_eq!(
            HostLifecycleTransition::parse("resume"),
            Some(HostLifecycleTransition::Resume)
        );
        assert_eq!(HostLifecycleTransition::parse("RESUME"), None);
    }

    #[test]
    fn reboot_and_resume_take_the_recovery_path() {
        assert!(HostLifecycleTransition::Boot.requires_recovery());
        assert!(HostLifecycleTransition::Resume.requires_recovery());
        assert!(!HostLifecycleTransition::Login.requires_recovery());
        assert!(HostLifecycleTransition::Suspend.may_invalidate_processes());
        assert!(!HostLifecycleTransition::Login.may_invalidate_processes());
    }
}
