//! `BackgroundContinuityRecord` and `ContinuityDimensions` (BS §77, schema
//! §1.44–§1.45).
//!
//! Continuity is an orthogonal interruption and availability substate. It
//! never replaces `ProductLifecycleState`, never owns a completion decision,
//! and never creates a second recovery or completion authority. The record is
//! a projection: the frontend renders it, and no continuity input can write
//! task, artifact, evidence, promotion, or completion truth.
//!
//! The aggregate state is derived deterministically by the precedence table of
//! BS §77.1, implemented in [`AggregateContinuityState::PRECEDENCE`] and
//! [`ContinuityDimensions::aggregate`]. `COMPLETED` is a derived mirror only:
//! it is reachable solely when the product lifecycle is `Packaging` or
//! `Completed` *and* the completion authority has accepted completion, and it
//! never outranks a recorded interruption.

use nirman_domain::lifecycle::ProductLifecycleState;
use serde::{Deserialize, Serialize};

/// UI connection dimension (`uiConnectionState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UiConnectionState {
    /// The presentation client is connected.
    Connected,
    /// The presentation client is closed, crashed, or unreachable.
    Disconnected,
}

impl UiConnectionState {
    /// Every member of the closed set.
    pub const ALL: [Self; 2] = [Self::Connected, Self::Disconnected];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connected => "CONNECTED",
            Self::Disconnected => "DISCONNECTED",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == token)
    }
}

/// Host dimension (`hostState`), owned by the supervisor/process authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HostState {
    /// The host is running normally.
    Online,
    /// The host is entering or leaving sleep/hibernation.
    Suspended,
    /// The host is shut down or unreachable.
    Offline,
    /// The host is restarting and its state is being reconstructed.
    Recovering,
}

impl HostState {
    /// Every member of the closed set.
    pub const ALL: [Self; 4] = [
        Self::Online,
        Self::Suspended,
        Self::Offline,
        Self::Recovering,
    ];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Online => "ONLINE",
            Self::Suspended => "SUSPENDED",
            Self::Offline => "OFFLINE",
            Self::Recovering => "RECOVERING",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == token)
    }
}

/// Emulator/device dimension (`deviceAvailabilityState`), owned by the
/// device-session/device-operation authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeviceAvailabilityState {
    /// A healthy emulator session exists.
    Available,
    /// No emulator session is usable; device-bound preview and evidence are
    /// invalidated.
    Unavailable,
    /// A new emulator session is being attached.
    Reattaching,
}

impl DeviceAvailabilityState {
    /// Every member of the closed set.
    pub const ALL: [Self; 3] = [Self::Available, Self::Unavailable, Self::Reattaching];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Available => "AVAILABLE",
            Self::Unavailable => "UNAVAILABLE",
            Self::Reattaching => "REATTACHING",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == token)
    }
}

/// Provider dimension (`providerAvailabilityState`), owned by the
/// integration/provider operationality authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProviderAvailabilityState {
    /// The provider is reachable and authenticated.
    Available,
    /// The provider is reachable but operating with reduced capability.
    Degraded,
    /// The provider cannot be reached.
    Unavailable,
    /// A user decision (credential, configuration, consent) is required.
    UserRequired,
}

impl ProviderAvailabilityState {
    /// Every member of the closed set.
    pub const ALL: [Self; 4] = [
        Self::Available,
        Self::Degraded,
        Self::Unavailable,
        Self::UserRequired,
    ];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Available => "AVAILABLE",
            Self::Degraded => "DEGRADED",
            Self::Unavailable => "UNAVAILABLE",
            Self::UserRequired => "USER_REQUIRED",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == token)
    }
}

/// Workspace lease dimension (`leaseState`), owned by `WorkspaceLeaseManager`
/// and its lease/fencing authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeaseState {
    /// A valid lease is held.
    Held,
    /// The lease expired without being renewed.
    Expired,
    /// A newer lease epoch fenced this one out.
    Fenced,
    /// A replacement lease is being acquired.
    Reacquiring,
}

impl LeaseState {
    /// Every member of the closed set.
    pub const ALL: [Self; 4] = [Self::Held, Self::Expired, Self::Fenced, Self::Reacquiring];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Held => "HELD",
            Self::Expired => "EXPIRED",
            Self::Fenced => "FENCED",
            Self::Reacquiring => "REACQUIRING",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == token)
    }
}

/// Reconciliation dimension (`reconciliationState`), owned by
/// `RecoveryAuthority`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReconciliationState {
    /// No unknown outcome exists.
    NotRequired,
    /// An unknown outcome must be reconciled before work continues.
    Required,
    /// Reconciliation is running.
    InProgress,
    /// Reconciliation resolved every unknown outcome.
    Resolved,
    /// Reconciliation cannot proceed without a decision.
    Blocked,
}

impl ReconciliationState {
    /// Every member of the closed set.
    pub const ALL: [Self; 5] = [
        Self::NotRequired,
        Self::Required,
        Self::InProgress,
        Self::Resolved,
        Self::Blocked,
    ];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotRequired => "NOT_REQUIRED",
            Self::Required => "REQUIRED",
            Self::InProgress => "IN_PROGRESS",
            Self::Resolved => "RESOLVED",
            Self::Blocked => "BLOCKED",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == token)
    }
}

/// The aggregate continuity state (`aggregateState`, schema §1.45).
///
/// [`Self::ALL`] is in precedence order, strongest first, exactly as BS §77.1
/// orders it. The schema field list uses a different (display) order; the
/// tokens are identical.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AggregateContinuityState {
    /// Deterministic authorities cannot safely continue; last checkpoint,
    /// diagnostics, leases, fencing state, and the evidence gap are preserved.
    SafelyFailed,
    /// An actual policy, credential, permission, or product decision is needed.
    UserRequired,
    /// An effect, lease, emulator session, or provider response is unknown.
    Reconciling,
    /// Interrupted work is being recovered.
    Recovering,
    /// The host is shut down or unreachable.
    HostOffline,
    /// The host is suspended.
    HostSuspended,
    /// No emulator session is usable.
    EmulatorUnavailable,
    /// The provider cannot be used.
    ProviderUnavailable,
    /// Only presentation is disconnected; eligible work may continue.
    UiDisconnected,
    /// Eligible background work may proceed.
    ActiveBackground,
    /// Derived mirror of an accepted completion decision; never set from
    /// continuity input.
    Completed,
}

impl AggregateContinuityState {
    /// Every state in precedence order, strongest first (BS §77.1).
    ///
    /// `COMPLETED` is last because it is the weakest claim: it holds only when
    /// no interruption or availability condition is recorded and the
    /// completion authority has accepted completion.
    pub const PRECEDENCE: [Self; 11] = [
        Self::SafelyFailed,
        Self::UserRequired,
        Self::Reconciling,
        Self::Recovering,
        Self::HostOffline,
        Self::HostSuspended,
        Self::EmulatorUnavailable,
        Self::ProviderUnavailable,
        Self::UiDisconnected,
        Self::ActiveBackground,
        Self::Completed,
    ];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SafelyFailed => "SAFELY_FAILED",
            Self::UserRequired => "USER_REQUIRED",
            Self::Reconciling => "RECONCILING",
            Self::Recovering => "RECOVERING",
            Self::HostOffline => "HOST_OFFLINE",
            Self::HostSuspended => "HOST_SUSPENDED",
            Self::EmulatorUnavailable => "EMULATOR_UNAVAILABLE",
            Self::ProviderUnavailable => "PROVIDER_UNAVAILABLE",
            Self::UiDisconnected => "UI_DISCONNECTED",
            Self::ActiveBackground => "ACTIVE_BACKGROUND",
            Self::Completed => "COMPLETED",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::PRECEDENCE
            .into_iter()
            .find(|state| state.as_str() == token)
    }

    /// Precedence rank: higher is stronger.
    fn rank(self) -> usize {
        Self::PRECEDENCE
            .iter()
            .position(|candidate| *candidate == self)
            .map(|index| Self::PRECEDENCE.len() - index)
            .unwrap_or(0)
    }

    /// The stronger of two states; ties keep `self`.
    fn strongest(self, other: Self) -> Self {
        if other.rank() > self.rank() {
            other
        } else {
            self
        }
    }
}

/// Why autonomous work may or may not resume (`resumeEligibility`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ResumeEligibility {
    /// Work may resume now.
    Eligible,
    /// Work waits for the host to be revalidated.
    WaitForHost,
    /// Work waits for a healthy emulator session.
    WaitForEmulator,
    /// Work waits for provider operationality.
    WaitForProvider,
    /// An unknown outcome must be reconciled first.
    ReconcileRequired,
    /// A user decision is required.
    UserRequired,
    /// Work must not resume.
    NotEligible,
}

impl ResumeEligibility {
    /// Every member of the closed set.
    pub const ALL: [Self; 7] = [
        Self::Eligible,
        Self::WaitForHost,
        Self::WaitForEmulator,
        Self::WaitForProvider,
        Self::ReconcileRequired,
        Self::UserRequired,
        Self::NotEligible,
    ];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Eligible => "ELIGIBLE",
            Self::WaitForHost => "WAIT_FOR_HOST",
            Self::WaitForEmulator => "WAIT_FOR_EMULATOR",
            Self::WaitForProvider => "WAIT_FOR_PROVIDER",
            Self::ReconcileRequired => "RECONCILE_REQUIRED",
            Self::UserRequired => "USER_REQUIRED",
            Self::NotEligible => "NOT_ELIGIBLE",
        }
    }

    /// Parse a canonical token.
    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == token)
    }
}

/// The orthogonal continuity dimensions (schema §1.44).
///
/// Dimensions change independently. The aggregate is recomputed from *all*
/// current dimensions, so a lower-precedence condition stays recorded while a
/// higher-precedence one is active, and clearing the stronger one never
/// blindly returns to `ACTIVE_BACKGROUND`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContinuityDimensions {
    /// Presentation connection.
    pub ui_connection_state: UiConnectionState,
    /// Host process/OS state.
    pub host_state: HostState,
    /// Emulator/device availability.
    pub device_availability_state: DeviceAvailabilityState,
    /// Provider operationality.
    pub provider_availability_state: ProviderAvailabilityState,
    /// Workspace lease state.
    pub lease_state: LeaseState,
    /// Unknown-outcome reconciliation.
    pub reconciliation_state: ReconciliationState,
}

impl Default for ContinuityDimensions {
    fn default() -> Self {
        Self {
            ui_connection_state: UiConnectionState::Connected,
            host_state: HostState::Online,
            device_availability_state: DeviceAvailabilityState::Available,
            provider_availability_state: ProviderAvailabilityState::Available,
            lease_state: LeaseState::Held,
            reconciliation_state: ReconciliationState::NotRequired,
        }
    }
}

impl ContinuityDimensions {
    /// The aggregate condition each dimension contributes, if any.
    ///
    /// The mapping is deterministic and documented here so no condition is
    /// silently dropped:
    ///
    /// | Dimension value | Aggregate token |
    /// |---|---|
    /// | `uiConnectionState = DISCONNECTED` | `UI_DISCONNECTED` |
    /// | `hostState = SUSPENDED` | `HOST_SUSPENDED` |
    /// | `hostState = OFFLINE` | `HOST_OFFLINE` |
    /// | `hostState = RECOVERING` | `RECOVERING` |
    /// | `deviceAvailabilityState = UNAVAILABLE` | `EMULATOR_UNAVAILABLE` |
    /// | `deviceAvailabilityState = REATTACHING` | `RECOVERING` |
    /// | `providerAvailabilityState = DEGRADED` or `UNAVAILABLE` | `PROVIDER_UNAVAILABLE` |
    /// | `providerAvailabilityState = USER_REQUIRED` | `USER_REQUIRED` |
    /// | `leaseState = EXPIRED` or `REACQUIRING` | `RECOVERING` |
    /// | `leaseState = FENCED` | `RECONCILING` |
    /// | `reconciliationState = REQUIRED` or `IN_PROGRESS` | `RECONCILING` |
    /// | `reconciliationState = BLOCKED` | `SAFELY_FAILED` |
    ///
    /// `REATTACHING` is reported as `RECOVERING` because the emulator is not
    /// usable yet and a reattachment is recovery in progress. `DEGRADED` is
    /// reported as `PROVIDER_UNAVAILABLE` because the canonical aggregate
    /// vocabulary has no degraded token and a degraded provider must never
    /// display as fully active. A `BLOCKED` reconciliation cannot proceed
    /// deterministically, so it is `SAFELY_FAILED`; `USER_REQUIRED` is reserved
    /// for an actual policy, credential, permission, or product decision.
    pub fn conditions(&self) -> Vec<AggregateContinuityState> {
        let mut conditions = Vec::new();
        if self.ui_connection_state == UiConnectionState::Disconnected {
            conditions.push(AggregateContinuityState::UiDisconnected);
        }
        match self.host_state {
            HostState::Online => {}
            HostState::Suspended => conditions.push(AggregateContinuityState::HostSuspended),
            HostState::Offline => conditions.push(AggregateContinuityState::HostOffline),
            HostState::Recovering => conditions.push(AggregateContinuityState::Recovering),
        }
        match self.device_availability_state {
            DeviceAvailabilityState::Available => {}
            DeviceAvailabilityState::Unavailable => {
                conditions.push(AggregateContinuityState::EmulatorUnavailable);
            }
            DeviceAvailabilityState::Reattaching => {
                conditions.push(AggregateContinuityState::Recovering);
            }
        }
        match self.provider_availability_state {
            ProviderAvailabilityState::Available => {}
            ProviderAvailabilityState::Degraded | ProviderAvailabilityState::Unavailable => {
                conditions.push(AggregateContinuityState::ProviderUnavailable);
            }
            ProviderAvailabilityState::UserRequired => {
                conditions.push(AggregateContinuityState::UserRequired);
            }
        }
        match self.lease_state {
            LeaseState::Held => {}
            LeaseState::Expired | LeaseState::Reacquiring => {
                conditions.push(AggregateContinuityState::Recovering);
            }
            LeaseState::Fenced => conditions.push(AggregateContinuityState::Reconciling),
        }
        match self.reconciliation_state {
            ReconciliationState::NotRequired | ReconciliationState::Resolved => {}
            ReconciliationState::Required | ReconciliationState::InProgress => {
                conditions.push(AggregateContinuityState::Reconciling);
            }
            ReconciliationState::Blocked => {
                conditions.push(AggregateContinuityState::SafelyFailed);
            }
        }
        conditions.sort_by_key(|condition| std::cmp::Reverse(condition.rank()));
        conditions.dedup();
        conditions
    }

    /// The aggregate state: the strongest recorded condition, or
    /// `ACTIVE_BACKGROUND` when every dimension is healthy.
    ///
    /// This never returns `COMPLETED`; completion is a mirror of an accepted
    /// completion decision, not a continuity input.
    pub fn aggregate(&self) -> AggregateContinuityState {
        self.conditions().into_iter().fold(
            AggregateContinuityState::ActiveBackground,
            AggregateContinuityState::strongest,
        )
    }

    /// The aggregate state including the completion mirror.
    ///
    /// `COMPLETED` is returned only when no dimension records a condition and
    /// the product lifecycle and the completion decision agree. BS §77.2 fixes
    /// the transition as `ProductLifecycleState=PACKAGING` +
    /// `CompletionDecision=COMPLETED → aggregateState=COMPLETED`, and BS §5.7.2
    /// makes `ProductLifecycleState.COMPLETED` the mirror of
    /// `CompletionState.COMPLETED`, never set ahead of it, so both lifecycle
    /// values are admitted. Either input alone is insufficient.
    pub fn aggregate_with_completion(
        &self,
        product_lifecycle: ProductLifecycleState,
        completion_accepted: bool,
    ) -> AggregateContinuityState {
        let aggregate = self.aggregate();
        if aggregate == AggregateContinuityState::ActiveBackground
            && matches!(
                product_lifecycle,
                ProductLifecycleState::Packaging | ProductLifecycleState::Completed
            )
            && completion_accepted
        {
            AggregateContinuityState::Completed
        } else {
            aggregate
        }
    }

    /// The resume eligibility implied by the dimensions.
    ///
    /// Strongest condition first; `ELIGIBLE` only when every dimension is
    /// healthy.
    pub fn resume_eligibility(&self) -> ResumeEligibility {
        match self.aggregate() {
            AggregateContinuityState::SafelyFailed => ResumeEligibility::NotEligible,
            AggregateContinuityState::UserRequired => ResumeEligibility::UserRequired,
            AggregateContinuityState::Reconciling => ResumeEligibility::ReconcileRequired,
            AggregateContinuityState::Recovering => ResumeEligibility::ReconcileRequired,
            AggregateContinuityState::HostOffline | AggregateContinuityState::HostSuspended => {
                ResumeEligibility::WaitForHost
            }
            AggregateContinuityState::EmulatorUnavailable => ResumeEligibility::WaitForEmulator,
            AggregateContinuityState::ProviderUnavailable => ResumeEligibility::WaitForProvider,
            AggregateContinuityState::UiDisconnected
            | AggregateContinuityState::ActiveBackground
            | AggregateContinuityState::Completed => ResumeEligibility::Eligible,
        }
    }
}

/// The canonical continuity record (schema §1.45).
///
/// Every field name matches the schema field list (serialized camelCase). The
/// record is a projection: writing it cannot change task, artifact, evidence,
/// promotion, or completion truth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundContinuityRecord {
    /// Continuity record identity.
    pub continuity_id: String,
    /// Owning project.
    pub project_id: String,
    /// Owning task.
    pub task_id: String,
    /// Workspace branch, when the task runs on one.
    pub branch_id: Option<String>,
    /// Last durable event sequence this projection reflects.
    pub last_durable_event_id: Option<u64>,
    /// Last checkpoint the record is anchored to.
    pub last_checkpoint_id: Option<String>,
    /// Supervisor instance that produced the record.
    pub supervisor_instance_id: String,
    /// Host session identity.
    pub host_session_id: String,
    /// Emulator/device session identity, when one exists.
    pub device_session_id: Option<String>,
    /// Provider session identity, when one exists.
    pub provider_session_id: Option<String>,
    /// Reference to the authoritative product lifecycle state.
    pub product_lifecycle_state_ref: String,
    /// The orthogonal dimensions.
    pub continuity_dimensions: ContinuityDimensions,
    /// Derived aggregate state.
    pub aggregate_state: AggregateContinuityState,
    /// What interrupted the work, when something did.
    pub interruption_cause: Option<String>,
    /// Whether and why work may resume.
    pub resume_eligibility: ResumeEligibility,
    /// Recovery actions the owning authorities require.
    pub required_recovery_actions: Vec<String>,
    /// Lease this record observes.
    pub lease_reference: Option<String>,
    /// Fencing token of that lease.
    pub fencing_token: Option<u64>,
    /// Transition event that produced this state.
    pub transition_event_id: Option<u64>,
    /// Decision identity of the owning authority.
    pub authority_decision_id: Option<String>,
    /// Checkpoint reference for recovery.
    pub checkpoint_reference: Option<String>,
    /// Reconciliation reference for an unknown outcome.
    pub reconciliation_reference: Option<String>,
    /// Last known-good preview or artifact reference.
    pub last_known_good_reference: Option<String>,
    /// Evidence status token of the underlying work.
    pub evidence_status: String,
    /// Evidence records supporting the record.
    pub evidence_references: Vec<String>,
    /// Monotonic projection version.
    pub state_version: u64,
    /// Last update, epoch seconds.
    pub updated_at: u64,
}

impl BackgroundContinuityRecord {
    /// Create a record with every optional reference unset.
    pub fn new(
        continuity_id: &str,
        project_id: &str,
        task_id: &str,
        supervisor_instance_id: &str,
        host_session_id: &str,
        product_lifecycle_state_ref: &str,
        updated_at: u64,
    ) -> Self {
        let dimensions = ContinuityDimensions::default();
        Self {
            continuity_id: continuity_id.to_owned(),
            project_id: project_id.to_owned(),
            task_id: task_id.to_owned(),
            branch_id: None,
            last_durable_event_id: None,
            last_checkpoint_id: None,
            supervisor_instance_id: supervisor_instance_id.to_owned(),
            host_session_id: host_session_id.to_owned(),
            device_session_id: None,
            provider_session_id: None,
            product_lifecycle_state_ref: product_lifecycle_state_ref.to_owned(),
            aggregate_state: dimensions.aggregate(),
            resume_eligibility: dimensions.resume_eligibility(),
            continuity_dimensions: dimensions,
            interruption_cause: None,
            required_recovery_actions: Vec::new(),
            lease_reference: None,
            fencing_token: None,
            transition_event_id: None,
            authority_decision_id: None,
            checkpoint_reference: None,
            reconciliation_reference: None,
            last_known_good_reference: None,
            evidence_status: String::new(),
            evidence_references: Vec::new(),
            state_version: 1,
            updated_at,
        }
    }

    /// Recompute the aggregate and resume eligibility from the current
    /// dimensions and advance the projection version.
    ///
    /// `completion_accepted` is the mirror of an accepted completion decision.
    /// It is not continuity input: it can only *display* `COMPLETED` when the
    /// product lifecycle is `Completed` and no condition is recorded.
    pub fn recompute(
        &mut self,
        product_lifecycle: ProductLifecycleState,
        completion_accepted: bool,
        updated_at: u64,
    ) {
        self.aggregate_state = self
            .continuity_dimensions
            .aggregate_with_completion(product_lifecycle, completion_accepted);
        self.resume_eligibility = self.continuity_dimensions.resume_eligibility();
        self.state_version += 1;
        self.updated_at = updated_at;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dimensions() -> ContinuityDimensions {
        ContinuityDimensions::default()
    }

    #[test]
    fn a_healthy_record_is_active_background() {
        assert_eq!(
            dimensions().aggregate(),
            AggregateContinuityState::ActiveBackground
        );
        assert!(dimensions().conditions().is_empty());
        assert_eq!(
            dimensions().resume_eligibility(),
            ResumeEligibility::Eligible
        );
    }

    #[test]
    fn every_single_dimension_change_maps_to_its_documented_aggregate() {
        let cases: Vec<(ContinuityDimensions, AggregateContinuityState)> = vec![
            (
                ContinuityDimensions {
                    ui_connection_state: UiConnectionState::Disconnected,
                    ..dimensions()
                },
                AggregateContinuityState::UiDisconnected,
            ),
            (
                ContinuityDimensions {
                    host_state: HostState::Suspended,
                    ..dimensions()
                },
                AggregateContinuityState::HostSuspended,
            ),
            (
                ContinuityDimensions {
                    host_state: HostState::Offline,
                    ..dimensions()
                },
                AggregateContinuityState::HostOffline,
            ),
            (
                ContinuityDimensions {
                    host_state: HostState::Recovering,
                    ..dimensions()
                },
                AggregateContinuityState::Recovering,
            ),
            (
                ContinuityDimensions {
                    device_availability_state: DeviceAvailabilityState::Unavailable,
                    ..dimensions()
                },
                AggregateContinuityState::EmulatorUnavailable,
            ),
            (
                ContinuityDimensions {
                    device_availability_state: DeviceAvailabilityState::Reattaching,
                    ..dimensions()
                },
                AggregateContinuityState::Recovering,
            ),
            (
                ContinuityDimensions {
                    provider_availability_state: ProviderAvailabilityState::Degraded,
                    ..dimensions()
                },
                AggregateContinuityState::ProviderUnavailable,
            ),
            (
                ContinuityDimensions {
                    provider_availability_state: ProviderAvailabilityState::Unavailable,
                    ..dimensions()
                },
                AggregateContinuityState::ProviderUnavailable,
            ),
            (
                ContinuityDimensions {
                    provider_availability_state: ProviderAvailabilityState::UserRequired,
                    ..dimensions()
                },
                AggregateContinuityState::UserRequired,
            ),
            (
                ContinuityDimensions {
                    lease_state: LeaseState::Expired,
                    ..dimensions()
                },
                AggregateContinuityState::Recovering,
            ),
            (
                ContinuityDimensions {
                    lease_state: LeaseState::Fenced,
                    ..dimensions()
                },
                AggregateContinuityState::Reconciling,
            ),
            (
                ContinuityDimensions {
                    lease_state: LeaseState::Reacquiring,
                    ..dimensions()
                },
                AggregateContinuityState::Recovering,
            ),
            (
                ContinuityDimensions {
                    reconciliation_state: ReconciliationState::Required,
                    ..dimensions()
                },
                AggregateContinuityState::Reconciling,
            ),
            (
                ContinuityDimensions {
                    reconciliation_state: ReconciliationState::InProgress,
                    ..dimensions()
                },
                AggregateContinuityState::Reconciling,
            ),
            (
                ContinuityDimensions {
                    reconciliation_state: ReconciliationState::Blocked,
                    ..dimensions()
                },
                AggregateContinuityState::SafelyFailed,
            ),
        ];
        for (dimensions, expected) in cases {
            assert_eq!(dimensions.aggregate(), expected, "{dimensions:?}");
        }
    }

    #[test]
    fn the_full_precedence_chain_is_exact() {
        let expected = [
            AggregateContinuityState::SafelyFailed,
            AggregateContinuityState::UserRequired,
            AggregateContinuityState::Reconciling,
            AggregateContinuityState::Recovering,
            AggregateContinuityState::HostOffline,
            AggregateContinuityState::HostSuspended,
            AggregateContinuityState::EmulatorUnavailable,
            AggregateContinuityState::ProviderUnavailable,
            AggregateContinuityState::UiDisconnected,
            AggregateContinuityState::ActiveBackground,
            AggregateContinuityState::Completed,
        ];
        assert_eq!(AggregateContinuityState::PRECEDENCE, expected);
        // Every adjacent pair: the earlier state wins when both are present.
        for pair in expected.windows(2) {
            assert_eq!(pair[0].strongest(pair[1]), pair[0]);
            assert_eq!(pair[1].strongest(pair[0]), pair[0]);
        }
    }

    #[test]
    fn concurrent_conditions_are_all_recorded_and_the_strongest_wins() {
        let dimensions = ContinuityDimensions {
            ui_connection_state: UiConnectionState::Disconnected,
            host_state: HostState::Suspended,
            device_availability_state: DeviceAvailabilityState::Unavailable,
            provider_availability_state: ProviderAvailabilityState::Unavailable,
            lease_state: LeaseState::Fenced,
            reconciliation_state: ReconciliationState::InProgress,
        };
        assert_eq!(
            dimensions.aggregate(),
            AggregateContinuityState::Reconciling,
            "reconciliation outranks host, emulator, provider, and UI conditions"
        );
        let conditions = dimensions.conditions();
        for expected in [
            AggregateContinuityState::Reconciling,
            AggregateContinuityState::HostSuspended,
            AggregateContinuityState::EmulatorUnavailable,
            AggregateContinuityState::ProviderUnavailable,
            AggregateContinuityState::UiDisconnected,
        ] {
            assert!(conditions.contains(&expected), "{expected:?} is lost");
        }
        assert_eq!(conditions[0], AggregateContinuityState::Reconciling);
    }

    #[test]
    fn clearing_a_stronger_condition_recomputes_from_all_dimensions() {
        let mut dimensions = ContinuityDimensions {
            ui_connection_state: UiConnectionState::Disconnected,
            host_state: HostState::Offline,
            ..dimensions()
        };
        assert_eq!(
            dimensions.aggregate(),
            AggregateContinuityState::HostOffline
        );
        dimensions.host_state = HostState::Online;
        assert_eq!(
            dimensions.aggregate(),
            AggregateContinuityState::UiDisconnected,
            "it must not blindly return to ACTIVE_BACKGROUND"
        );
        dimensions.ui_connection_state = UiConnectionState::Connected;
        assert_eq!(
            dimensions.aggregate(),
            AggregateContinuityState::ActiveBackground
        );
    }

    #[test]
    fn completed_is_only_a_mirror_of_an_accepted_completion() {
        let dimensions = dimensions();
        assert_eq!(
            dimensions.aggregate_with_completion(ProductLifecycleState::Implementing, true),
            AggregateContinuityState::ActiveBackground,
            "a completion decision without the lifecycle state is not enough"
        );
        assert_eq!(
            dimensions.aggregate_with_completion(ProductLifecycleState::Completed, false),
            AggregateContinuityState::ActiveBackground,
            "the lifecycle state without the accepted decision is not enough"
        );
        assert_eq!(
            dimensions.aggregate_with_completion(ProductLifecycleState::Completed, true),
            AggregateContinuityState::Completed
        );
        // A recorded interruption outranks the mirror.
        let interrupted = ContinuityDimensions {
            ui_connection_state: UiConnectionState::Disconnected,
            ..dimensions
        };
        assert_eq!(
            interrupted.aggregate_with_completion(ProductLifecycleState::Completed, true),
            AggregateContinuityState::UiDisconnected
        );
    }

    #[test]
    fn packaging_with_an_accepted_completion_is_completed() {
        // BS §77.2: `ProductLifecycleState=PACKAGING` +
        // `CompletionDecision=COMPLETED` → `aggregateState=COMPLETED`. The
        // lifecycle reaches `COMPLETED` only after the decision is committed
        // (BS §5.7.2), so the Packaging window must already mirror it.
        let dimensions = dimensions();
        assert_eq!(
            dimensions.aggregate_with_completion(ProductLifecycleState::Packaging, true),
            AggregateContinuityState::Completed
        );
        assert_eq!(
            dimensions.aggregate_with_completion(ProductLifecycleState::Packaging, false),
            AggregateContinuityState::ActiveBackground,
            "packaging alone is not completion"
        );
        // A recorded interruption still outranks the mirror.
        let interrupted = ContinuityDimensions {
            host_state: HostState::Offline,
            ..dimensions
        };
        assert_eq!(
            interrupted.aggregate_with_completion(ProductLifecycleState::Packaging, true),
            AggregateContinuityState::HostOffline
        );
    }

    #[test]
    fn aggregate_never_yields_completed_without_the_mirror() {
        for dimensions in [
            dimensions(),
            ContinuityDimensions {
                host_state: HostState::Offline,
                ..dimensions()
            },
        ] {
            assert_ne!(dimensions.aggregate(), AggregateContinuityState::Completed);
        }
    }

    #[test]
    fn recompute_advances_the_state_version_and_keeps_the_mirror_out_of_input() {
        let mut record =
            BackgroundContinuityRecord::new("c-1", "p", "t", "sup-1", "host-1", "lifecycle:1", 10);
        assert_eq!(record.state_version, 1);
        assert_eq!(
            record.aggregate_state,
            AggregateContinuityState::ActiveBackground
        );

        record.continuity_dimensions.host_state = HostState::Suspended;
        record.recompute(ProductLifecycleState::Implementing, false, 11);
        assert_eq!(record.state_version, 2);
        assert_eq!(
            record.aggregate_state,
            AggregateContinuityState::HostSuspended
        );
        assert_eq!(record.resume_eligibility, ResumeEligibility::WaitForHost);
        assert_eq!(record.updated_at, 11);

        record.continuity_dimensions.host_state = HostState::Online;
        record.recompute(ProductLifecycleState::Completed, true, 12);
        assert_eq!(record.aggregate_state, AggregateContinuityState::Completed);
    }

    #[test]
    fn tokens_round_trip_for_every_dimension() {
        for state in UiConnectionState::ALL {
            assert_eq!(UiConnectionState::parse(state.as_str()), Some(state));
        }
        for state in HostState::ALL {
            assert_eq!(HostState::parse(state.as_str()), Some(state));
        }
        for state in DeviceAvailabilityState::ALL {
            assert_eq!(DeviceAvailabilityState::parse(state.as_str()), Some(state));
        }
        for state in ProviderAvailabilityState::ALL {
            assert_eq!(
                ProviderAvailabilityState::parse(state.as_str()),
                Some(state)
            );
        }
        for state in LeaseState::ALL {
            assert_eq!(LeaseState::parse(state.as_str()), Some(state));
        }
        for state in ReconciliationState::ALL {
            assert_eq!(ReconciliationState::parse(state.as_str()), Some(state));
        }
        for state in AggregateContinuityState::PRECEDENCE {
            assert_eq!(AggregateContinuityState::parse(state.as_str()), Some(state));
        }
        for state in ResumeEligibility::ALL {
            assert_eq!(ResumeEligibility::parse(state.as_str()), Some(state));
        }
    }
}
