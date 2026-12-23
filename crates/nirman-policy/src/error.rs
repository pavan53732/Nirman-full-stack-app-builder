//! Typed policy errors.

use crate::sandbox::SandboxProfile;
use std::fmt;

/// A refused policy operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyError {
    /// A worker attempted to move itself to a less restrictive sandbox
    /// profile (technical architecture §9.1).
    ProfileDowngradeDenied {
        /// The profile in effect.
        current: SandboxProfile,
        /// The weaker profile that was requested.
        requested: SandboxProfile,
    },
    /// The workspace root is unusable: it must be an absolute path that
    /// normalizes without escaping the filesystem root.
    InvalidWorkspaceRoot,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ProfileDowngradeDenied { current, requested } => write!(
                f,
                "cannot weaken sandbox profile from {current} to {requested}: \
                 a worker may not switch itself to a less restrictive profile"
            ),
            Self::InvalidWorkspaceRoot => f.write_str(
                "the workspace root must be an absolute path that does not escape the \
                 filesystem root",
            ),
        }
    }
}

impl std::error::Error for PolicyError {}
