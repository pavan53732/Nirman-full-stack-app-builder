//! Stable identifiers. Each is a newtype over a string so that a durable
//! record's identity survives process restart unchanged.

use std::fmt;

macro_rules! id_type {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        impl $name {
            /// Wrap an existing identifier string.
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            /// Borrow the identifier as a string.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

id_type!(
    /// Identifies a task in the durable ledger.
    TaskId
);
id_type!(
    /// Identifies a project workspace.
    ProjectId
);
id_type!(
    /// Identifies a worker process incarnation.
    WorkerId
);
id_type!(
    /// Identifies a worker lease.
    LeaseId
);
id_type!(
    /// Identifies a durable checkpoint.
    CheckpointId
);
id_type!(
    /// Identifies an evidence record.
    EvidenceId
);
id_type!(
    /// Identifies a built artifact.
    ArtifactId
);
id_type!(
    /// Identifies a preview revision.
    PreviewId
);
id_type!(
    /// Correlates one command with its events and results.
    CorrelationId
);
