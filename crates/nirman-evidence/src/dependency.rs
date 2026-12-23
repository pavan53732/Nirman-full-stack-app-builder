//! The canonical `EvidenceDependency` record (nirman-schemas.md §2.30;
//! TA §36.4) and the deterministic invalidation reason the evidence authority
//! attaches when a dependency changes.

use std::fmt;

use nirman_domain::ids::EvidenceId;

/// The canonical `dependencyType` vocabulary of `EvidenceDependency`.
///
/// The tokens are exactly the nine values of nirman-schemas.md §2.30:
/// `source | asset | toolchain | device | artifact | integration | policy |
/// checkpoint | environment`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DependencyType {
    /// Source revision or source content changed.
    Source,
    /// Asset manifest changed.
    Asset,
    /// Toolchain lock changed.
    Toolchain,
    /// Emulator or device session changed.
    Device,
    /// Artifact identity changed.
    Artifact,
    /// A required integration changed.
    Integration,
    /// Validation policy version changed.
    Policy,
    /// Checkpoint identity changed.
    Checkpoint,
    /// Environment identity changed.
    Environment,
}

impl DependencyType {
    /// Every dependency type, in canonical order.
    pub const ALL: [Self; 9] = [
        Self::Source,
        Self::Asset,
        Self::Toolchain,
        Self::Device,
        Self::Artifact,
        Self::Integration,
        Self::Policy,
        Self::Checkpoint,
        Self::Environment,
    ];

    /// The canonical lowercase token written by nirman-schemas.md §2.30.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Asset => "asset",
            Self::Toolchain => "toolchain",
            Self::Device => "device",
            Self::Artifact => "artifact",
            Self::Integration => "integration",
            Self::Policy => "policy",
            Self::Checkpoint => "checkpoint",
            Self::Environment => "environment",
        }
    }
}

impl fmt::Display for DependencyType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Identifies one `EvidenceDependency` record.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EvidenceDependencyId(String);

impl EvidenceDependencyId {
    /// Wrap an existing dependency identifier.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Borrow the identifier as a string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EvidenceDependencyId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Why the evidence authority retired a dependency or an evidence record.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum InvalidationCause {
    /// A dependency identity of this type changed.
    DependencyChanged {
        /// The dependency type that changed.
        dependency_type: DependencyType,
        /// The identity that changed, for example a source revision.
        dependency_identity: String,
    },
    /// Another evidence record is no longer current.
    EvidenceInvalidated {
        /// The evidence record that is no longer current.
        evidence_id: EvidenceId,
    },
    /// A newer record superseded this one.
    Superseded {
        /// The superseded record.
        evidence_id: EvidenceId,
        /// The record that supersedes it.
        superseded_by: EvidenceId,
    },
    /// An authority explicitly invalidated the record.
    Explicit,
    /// The record's declared freshness interval elapsed.
    Expired {
        /// The instant the interval expired, in milliseconds since the epoch.
        expires_at_ms: u64,
        /// The instant the expiry was evaluated at.
        evaluated_at_ms: u64,
    },
}

/// A deterministic explanation of why evidence stopped being current.
///
/// The same dependency change always produces the same reason, so a stored
/// reason can be compared byte for byte across runs.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct InvalidationReason {
    /// The structured cause.
    pub cause: InvalidationCause,
    /// The event that recorded the change, when one exists.
    pub event_id: Option<String>,
    /// Human-readable detail; never the sole basis of a decision.
    pub detail: String,
}

impl InvalidationReason {
    /// A dependency identity changed.
    pub fn dependency_changed(
        dependency_type: DependencyType,
        dependency_identity: impl Into<String>,
        event_id: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            cause: InvalidationCause::DependencyChanged {
                dependency_type,
                dependency_identity: dependency_identity.into(),
            },
            event_id: Some(event_id.into()),
            detail: detail.into(),
        }
    }

    /// Another evidence record is no longer current.
    pub fn evidence_invalidated(
        evidence_id: EvidenceId,
        event_id: Option<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            cause: InvalidationCause::EvidenceInvalidated { evidence_id },
            event_id,
            detail: detail.into(),
        }
    }

    /// A newer record supersedes an older one.
    pub fn superseded(evidence_id: EvidenceId, superseded_by: EvidenceId) -> Self {
        Self {
            cause: InvalidationCause::Superseded {
                evidence_id,
                superseded_by,
            },
            event_id: None,
            detail: "a newer evidence record supersedes this one".to_string(),
        }
    }

    /// An authority explicitly invalidated the record.
    pub fn explicit(detail: impl Into<String>) -> Self {
        Self {
            cause: InvalidationCause::Explicit,
            event_id: None,
            detail: detail.into(),
        }
    }

    /// The record's declared freshness interval elapsed.
    ///
    /// The reason is fully determined by its inputs, so two evaluations at the
    /// same instant compare equal byte for byte.
    pub fn expired(expires_at_ms: u64, evaluated_at_ms: u64) -> Self {
        Self {
            cause: InvalidationCause::Expired {
                expires_at_ms,
                evaluated_at_ms,
            },
            event_id: None,
            detail: "the declared freshness interval elapsed".to_string(),
        }
    }
}

impl fmt::Display for InvalidationReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.cause {
            InvalidationCause::DependencyChanged {
                dependency_type,
                dependency_identity,
            } => write!(
                formatter,
                "{dependency_type} dependency {dependency_identity} changed"
            )?,
            InvalidationCause::EvidenceInvalidated { evidence_id } => {
                write!(formatter, "evidence {evidence_id} is no longer current")?;
            }
            InvalidationCause::Superseded {
                evidence_id,
                superseded_by,
            } => write!(
                formatter,
                "evidence {evidence_id} was superseded by {superseded_by}"
            )?,
            InvalidationCause::Explicit => formatter.write_str("explicit invalidation")?,
            InvalidationCause::Expired {
                expires_at_ms,
                evaluated_at_ms,
            } => write!(
                formatter,
                "freshness expired at {expires_at_ms} (evaluated at {evaluated_at_ms})"
            )?,
        }
        if let Some(event_id) = &self.event_id {
            write!(formatter, " (event {event_id})")?;
        }
        if !self.detail.is_empty() {
            write!(formatter, ": {}", self.detail)?;
        }
        Ok(())
    }
}

/// One dependency edge of an evidence record, field for field with
/// nirman-schemas.md §2.30.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceDependency {
    /// Canonical `dependencyId`.
    pub dependency_id: EvidenceDependencyId,
    /// Canonical `evidenceId`: the record that depends on this edge.
    pub evidence_id: EvidenceId,
    /// Canonical `dependencyType`.
    pub dependency_type: DependencyType,
    /// Canonical `dependencyIdentity`: revision, lock, session, or policy id.
    pub dependency_identity: String,
    /// Canonical `validFromEventId`.
    pub valid_from_event_id: String,
    /// Canonical `invalidatedByEventId`, written only by the authority.
    pub invalidated_by_event_id: Option<String>,
    /// Canonical `invalidationReason`, written only by the authority.
    pub invalidation_reason: Option<InvalidationReason>,
}

impl EvidenceDependency {
    /// Create a valid dependency edge.
    pub fn new(
        dependency_id: EvidenceDependencyId,
        evidence_id: EvidenceId,
        dependency_type: DependencyType,
        dependency_identity: impl Into<String>,
        valid_from_event_id: impl Into<String>,
    ) -> Self {
        Self {
            dependency_id,
            evidence_id,
            dependency_type,
            dependency_identity: dependency_identity.into(),
            valid_from_event_id: valid_from_event_id.into(),
            invalidated_by_event_id: None,
            invalidation_reason: None,
        }
    }

    /// Whether the dependency still describes a current identity.
    ///
    /// Both authority-written fields count: a dependency that carries an
    /// `invalidationReason` is retired even when the event id was not
    /// recorded alongside it, which is exactly how the graph treats it.
    pub fn is_valid(&self) -> bool {
        self.invalidated_by_event_id.is_none() && self.invalidation_reason.is_none()
    }
}
