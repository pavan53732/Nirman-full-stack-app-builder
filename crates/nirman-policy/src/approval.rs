//! Policy-bound approvals (build spec §23.7, §26.13; technical architecture
//! §16.2.1, §23.6).
//!
//! An approval request is a question bound to one exact action: its
//! fingerprint covers the action, the worker, the workspace, the path or
//! destination, and the policy rule that produced it. A grant authorizes
//! nothing beyond that binding plus the task and policy revisions it was
//! issued against, and a request expires by context change or by the
//! per-project clock (default 24 hours, range 1–168 hours; build spec §80.3),
//! whichever comes first (build spec §26.13).
//!
//! Nothing here executes an operation or commits authoritative state.
//! [`ApprovalGatePolicyEngine`] is the three-outcome classifier and approval
//! card producer inside `PolicyAuthority`, [`RiskClassifier`](crate::RiskClassifier)
//! feeds its risk input, and [`DestructiveActionConfirmationFlow`] is the
//! `HARD_GATED` confirmation path for destructive operations (technical
//! architecture §44.3.1).

use crate::PolicyOutcome;
use crate::engine::PolicyEngine;
use crate::request::{OperationKind, PolicyDecision, PolicyRequest};
use crate::risk::RiskClass;
use std::fmt;
use std::time::Duration;

/// The canonical permission events an approval can emit (build spec §11.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalEventKind {
    /// A durable approval request was created.
    Requested,
    /// The user or an authorized policy granted the request.
    Granted,
    /// The user or an authorized policy denied the request.
    Denied,
    /// The request expired by context change or by the clock.
    Expired,
}

impl ApprovalEventKind {
    /// Every approval event, in lifecycle order.
    pub const ALL: [Self; 4] = [Self::Requested, Self::Granted, Self::Denied, Self::Expired];

    /// The event name used in the durable event store (build spec §11.4).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "approval_requested",
            Self::Granted => "approval_granted",
            Self::Denied => "approval_denied",
            Self::Expired => "approval_expired",
        }
    }
}

/// The choices an approval request offers (build spec §26.13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalChoice {
    /// Approve this exact action once.
    ApproveOnce,
    /// Approve matching actions for the rest of the session.
    ApproveForSession,
    /// Deny this exact action once.
    DenyOnce,
    /// Deny the whole task.
    DenyTask,
    /// Keep the task and wait until later.
    PauseUntilLater,
}

impl ApprovalChoice {
    /// Every choice, in the order of build spec §26.13.
    pub const ALL: [Self; 5] = [
        Self::ApproveOnce,
        Self::ApproveForSession,
        Self::DenyOnce,
        Self::DenyTask,
        Self::PauseUntilLater,
    ];

    /// Whether the choice grants the action.
    #[must_use]
    pub const fn grants(self) -> bool {
        matches!(self, Self::ApproveOnce | Self::ApproveForSession)
    }

    /// The scope a granting choice authorizes, if any.
    #[must_use]
    pub const fn scope(self) -> Option<ApprovalScope> {
        match self {
            Self::ApproveOnce => Some(ApprovalScope::Once),
            Self::ApproveForSession => Some(ApprovalScope::Session),
            Self::DenyOnce | Self::DenyTask | Self::PauseUntilLater => None,
        }
    }
}

/// How long a grant remains valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalScope {
    /// The exact bound action, once.
    Once,
    /// Matching bound actions for the rest of one session.
    Session,
}

impl ApprovalScope {
    /// The scope name used in records.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::Session => "session",
        }
    }
}

/// The exact identity an approval is bound to.
///
/// The fingerprint covers every field that distinguishes one action from
/// another. It deliberately excludes the task and policy revisions: those are
/// part of [`ApprovalContext`], so a revision change is detected as a context
/// change rather than silently producing a different fingerprint.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ApprovalBinding {
    /// The exact action, rendered from the request.
    pub action: String,
    /// The canonical worker-role label of the requesting worker.
    pub worker_role: String,
    /// The workspace the action runs in.
    pub workspace_id: String,
    /// The path or network destination the action touches, when it has one.
    pub path_or_destination: Option<String>,
    /// The stable identifier of the policy rule that produced the decision.
    pub policy_rule: String,
}

impl ApprovalBinding {
    /// The deterministic fingerprint of the binding.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        fingerprint(&[
            &self.action,
            &self.worker_role,
            &self.workspace_id,
            self.path_or_destination.as_deref().unwrap_or(""),
            &self.policy_rule,
        ])
    }
}

/// The policy context an approval was issued against.
///
/// A pending approval expires immediately when any component changes: the
/// bound action, the task state, or the policy (build spec §26.13).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ApprovalContext {
    /// The fingerprint of the bound action.
    pub action_fingerprint: String,
    /// The task revision at issuance.
    pub task_revision: u64,
    /// The policy revision at issuance.
    pub policy_revision: u64,
}

/// Why a pending approval expired (build spec §26.13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalExpiryReason {
    /// The bound action, task state, or policy context changed.
    ContextExpiry,
    /// The per-project approval-expiry clock elapsed.
    ClockExpiry,
}

impl ApprovalExpiryReason {
    /// The reason name used in records.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ContextExpiry => "context_expiry",
            Self::ClockExpiry => "clock_expiry",
        }
    }
}

/// A refused approval-expiry clock value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalExpiryError {
    /// The requested number of hours is outside the fixed range.
    OutOfRange {
        /// The requested number of hours.
        requested_hours: u64,
    },
}

impl fmt::Display for ApprovalExpiryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfRange { requested_hours } => write!(
                f,
                "the approval-expiry clock must be {}-{} hours, not {requested_hours}",
                ApprovalExpiryClock::MIN_HOURS,
                ApprovalExpiryClock::MAX_HOURS
            ),
        }
    }
}

impl std::error::Error for ApprovalExpiryError {}

/// The per-project approval-expiry clock (build spec §80.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApprovalExpiryClock {
    hours: u64,
}

impl ApprovalExpiryClock {
    /// The owner-approved default: 24 hours.
    pub const DEFAULT_HOURS: u64 = 24;
    /// The owner-approved minimum: 1 hour.
    pub const MIN_HOURS: u64 = 1;
    /// The owner-approved maximum: 168 hours.
    pub const MAX_HOURS: u64 = 168;

    /// Creates a clock of `hours`, which must be within 1–168.
    ///
    /// # Errors
    ///
    /// Returns [`ApprovalExpiryError::OutOfRange`] outside that range.
    pub fn from_hours(hours: u64) -> Result<Self, ApprovalExpiryError> {
        if (Self::MIN_HOURS..=Self::MAX_HOURS).contains(&hours) {
            Ok(Self { hours })
        } else {
            Err(ApprovalExpiryError::OutOfRange {
                requested_hours: hours,
            })
        }
    }

    /// The configured number of hours.
    #[must_use]
    pub const fn hours(self) -> u64 {
        self.hours
    }

    /// The clock limit as a duration.
    #[must_use]
    pub const fn limit(self) -> Duration {
        Duration::from_secs(self.hours.saturating_mul(60 * 60))
    }
}

impl Default for ApprovalExpiryClock {
    fn default() -> Self {
        Self {
            hours: Self::DEFAULT_HOURS,
        }
    }
}

/// The identity a request is issued under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalIdentity {
    /// The task the request belongs to.
    pub task_id: String,
    /// The request identity.
    pub request_id: String,
    /// The workspace the action runs in.
    pub workspace_id: String,
    /// The task revision at issuance.
    pub task_revision: u64,
    /// The policy revision at issuance.
    pub policy_revision: u64,
}

impl ApprovalIdentity {
    /// Creates an identity.
    #[must_use]
    pub fn new(
        task_id: impl Into<String>,
        request_id: impl Into<String>,
        workspace_id: impl Into<String>,
        task_revision: u64,
        policy_revision: u64,
    ) -> Self {
        Self {
            task_id: task_id.into(),
            request_id: request_id.into(),
            workspace_id: workspace_id.into(),
            task_revision,
            policy_revision,
        }
    }
}

/// A durable request for a user or policy decision.
///
/// Every field the approval card must show (technical architecture §23.6) is
/// present: the exact action, worker, workspace, path or destination, policy
/// rule, risk explanation, requested data, predicted side effect, and
/// choices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRequest {
    /// The request identity.
    pub request_id: String,
    /// The task the request belongs to.
    pub task_id: String,
    /// The exact binding the approval covers.
    pub binding: ApprovalBinding,
    /// The task revision at issuance.
    pub task_revision: u64,
    /// The policy revision at issuance.
    pub policy_revision: u64,
    /// The risk class assigned by the classifier.
    pub risk_class: RiskClass,
    /// Why the action carries that risk.
    pub risk_explanation: String,
    /// The data the action would read or send.
    pub requested_data: Vec<String>,
    /// The side effect the action would have if approved.
    pub predicted_side_effect: String,
    /// The choices offered to the user.
    pub choices: Vec<ApprovalChoice>,
    /// The policy outcome that generated the request.
    pub policy_outcome: PolicyOutcome,
}

impl ApprovalRequest {
    /// Builds a request from the policy decision for `request`.
    #[must_use]
    pub fn from_decision(
        identity: &ApprovalIdentity,
        request: &PolicyRequest,
        decision: &PolicyDecision,
    ) -> Self {
        Self {
            request_id: identity.request_id.clone(),
            task_id: identity.task_id.clone(),
            binding: ApprovalBinding {
                action: describe_action(request),
                worker_role: request.worker_role.clone(),
                workspace_id: identity.workspace_id.clone(),
                path_or_destination: request
                    .path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .or_else(|| request.network_destination.clone()),
                policy_rule: decision.matched_rule.to_owned(),
            },
            task_revision: identity.task_revision,
            policy_revision: identity.policy_revision,
            risk_class: decision.risk_class,
            risk_explanation: format!(
                "the RiskClassifier assigned risk class {}: {}",
                decision.risk_class, decision.reason
            ),
            requested_data: requested_data(request),
            predicted_side_effect: predicted_side_effect(request),
            choices: ApprovalChoice::ALL.to_vec(),
            policy_outcome: decision.outcome,
        }
    }

    /// The fingerprint of the bound action.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        self.binding.fingerprint()
    }

    /// The policy context of the request.
    #[must_use]
    pub fn context(&self) -> ApprovalContext {
        ApprovalContext {
            action_fingerprint: self.fingerprint(),
            task_revision: self.task_revision,
            policy_revision: self.policy_revision,
        }
    }

    /// Whether the request has expired, given the current context and the
    /// time elapsed since it was created.
    ///
    /// Context expiry wins when both apply: either way the request is
    /// expired, and the request must never be reused.
    #[must_use]
    pub fn expiry(
        &self,
        current_context: &ApprovalContext,
        elapsed: Duration,
        clock: ApprovalExpiryClock,
    ) -> Option<ApprovalExpiryReason> {
        if current_context != &self.context() {
            Some(ApprovalExpiryReason::ContextExpiry)
        } else if elapsed >= clock.limit() {
            Some(ApprovalExpiryReason::ClockExpiry)
        } else {
            None
        }
    }

    /// Whether the request is still pending, given the current context and
    /// elapsed time.
    #[must_use]
    pub fn is_pending(
        &self,
        current_context: &ApprovalContext,
        elapsed: Duration,
        clock: ApprovalExpiryClock,
    ) -> bool {
        self.expiry(current_context, elapsed, clock).is_none()
    }
}

/// A recorded approval of one bound action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalGrant {
    /// The exact context that was approved.
    pub context: ApprovalContext,
    /// Whether the grant covers one action or the session.
    pub scope: ApprovalScope,
    /// The session that bounds a session-scoped grant.
    pub session_id: Option<String>,
}

impl ApprovalGrant {
    /// Records a grant for a granting choice, if the choice grants.
    ///
    /// A session-scoped grant requires a session identity; without one it is
    /// refused rather than widened to an unbounded approval.
    #[must_use]
    pub fn from_choice(
        request: &ApprovalRequest,
        choice: ApprovalChoice,
        session_id: Option<&str>,
    ) -> Option<Self> {
        let scope = choice.scope()?;
        if scope == ApprovalScope::Session && session_id.is_none() {
            return None;
        }
        Some(Self {
            context: request.context(),
            scope,
            session_id: session_id.map(str::to_owned),
        })
    }

    /// Whether this grant authorizes `request` in `session_id`.
    ///
    /// The context must match exactly, so a grant issued before a task or
    /// policy revision change authorizes nothing afterwards. A session grant
    /// additionally ends with its session.
    #[must_use]
    pub fn authorizes(&self, request: &ApprovalRequest, session_id: Option<&str>) -> bool {
        if self.context != request.context() {
            return false;
        }
        match self.scope {
            ApprovalScope::Once => true,
            ApprovalScope::Session => {
                self.session_id.is_some() && self.session_id.as_deref() == session_id
            }
        }
    }
}

/// The outcome of one approval-gate evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalGateDecision {
    /// The three-outcome policy decision.
    pub decision: PolicyDecision,
    /// The approval request raised for the action, when one is required.
    pub approval: Option<ApprovalRequest>,
}

impl ApprovalGateDecision {
    /// The three-outcome policy decision.
    #[must_use]
    pub const fn outcome(&self) -> PolicyOutcome {
        self.decision.outcome
    }

    /// Whether an approval request is pending.
    #[must_use]
    pub const fn requires_approval(&self) -> bool {
        self.approval.is_some()
    }

    /// The pending approval request, if any.
    #[must_use]
    pub fn approval(&self) -> Option<&ApprovalRequest> {
        self.approval.as_ref()
    }

    /// Whether `grant` authorizes the pending request in `session_id`.
    #[must_use]
    pub fn grants(&self, grant: &ApprovalGrant, session_id: Option<&str>) -> bool {
        self.approval
            .as_ref()
            .is_some_and(|request| grant.authorizes(request, session_id))
    }
}

/// The three-outcome classifier and approval-card producer of
/// `PolicyAuthority` (an alias of the allow/ask/deny classifier, technical
/// architecture §57.12).
#[derive(Debug, Clone)]
pub struct ApprovalGatePolicyEngine {
    engine: PolicyEngine,
    expiry: ApprovalExpiryClock,
}

impl ApprovalGatePolicyEngine {
    /// Wraps `engine` with the default 24-hour approval-expiry clock.
    #[must_use]
    pub fn new(engine: PolicyEngine) -> Self {
        Self {
            engine,
            expiry: ApprovalExpiryClock::default(),
        }
    }

    /// Sets the per-project approval-expiry clock.
    #[must_use]
    pub fn with_expiry(mut self, expiry: ApprovalExpiryClock) -> Self {
        self.expiry = expiry;
        self
    }

    /// The configured approval-expiry clock.
    #[must_use]
    pub const fn expiry(&self) -> ApprovalExpiryClock {
        self.expiry
    }

    /// The wrapped policy engine.
    #[must_use]
    pub const fn engine(&self) -> &PolicyEngine {
        &self.engine
    }

    /// The three-outcome decision for `request`.
    #[must_use]
    pub fn decide(&self, request: &PolicyRequest) -> PolicyDecision {
        self.engine.evaluate(request)
    }

    /// Evaluates `request` and raises the approval request when one is due.
    ///
    /// An `ASK` decision always has an approval. A `DENY` decision for a
    /// `HARD_GATED` action additionally raises the destructive-action
    /// confirmation of [`DestructiveActionConfirmationFlow`]; the decision
    /// stays `DENY`, and a grant authorizes only the exact bound action.
    #[must_use]
    pub fn gate(
        &self,
        identity: &ApprovalIdentity,
        request: &PolicyRequest,
    ) -> ApprovalGateDecision {
        let decision = self.decide(request);
        let approval = match decision.outcome {
            PolicyOutcome::Ask => {
                Some(ApprovalRequest::from_decision(identity, request, &decision))
            }
            PolicyOutcome::Deny => {
                DestructiveActionConfirmationFlow::new().confirm(identity, request, &decision)
            }
            PolicyOutcome::Allow => None,
        };
        ApprovalGateDecision { decision, approval }
    }
}

/// The `HARD_GATED` confirmation path for destructive operations (an alias of
/// the `DENY` outcome path, technical architecture §57.12).
///
/// It raises an approval request for a destructive action so the user can
/// decide, but it never changes the policy decision and holds no state of its
/// own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DestructiveActionConfirmationFlow;

impl DestructiveActionConfirmationFlow {
    /// Creates the flow.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Raises the confirmation request for a denied `HARD_GATED` action.
    ///
    /// Returns `None` for any decision that is not a `DENY` of a
    /// `HARD_GATED` action; the ordinary `ASK` path is handled by
    /// [`ApprovalGatePolicyEngine::gate`].
    #[must_use]
    pub fn confirm(
        &self,
        identity: &ApprovalIdentity,
        request: &PolicyRequest,
        decision: &PolicyDecision,
    ) -> Option<ApprovalRequest> {
        if decision.outcome != PolicyOutcome::Deny || decision.risk_class != RiskClass::HARD_GATED {
            return None;
        }
        Some(ApprovalRequest::from_decision(identity, request, decision))
    }
}

/// Renders the exact action of a request.
fn describe_action(request: &PolicyRequest) -> String {
    match request.operation {
        OperationKind::ReadFile => format!(
            "read file {}",
            request
                .path
                .as_ref()
                .map_or_else(|| "<missing>".to_owned(), |path| path.display().to_string())
        ),
        OperationKind::WriteFile => format!(
            "write file {}",
            request
                .path
                .as_ref()
                .map_or_else(|| "<missing>".to_owned(), |path| path.display().to_string())
        ),
        OperationKind::ExecuteCommand => format!(
            "execute command {}",
            request.command.as_deref().unwrap_or("<missing>")
        ),
        OperationKind::NetworkRequest => format!(
            "network request {} to {}",
            request
                .network_category
                .map_or("<unclassified>", |category| category.as_str()),
            request.network_destination.as_deref().unwrap_or("<none>")
        ),
    }
}

/// The data the action would touch.
fn requested_data(request: &PolicyRequest) -> Vec<String> {
    match request.operation {
        OperationKind::ReadFile | OperationKind::WriteFile => request
            .path
            .as_ref()
            .map(|path| vec![path.display().to_string()])
            .unwrap_or_default(),
        OperationKind::ExecuteCommand => request.command.iter().cloned().collect(),
        OperationKind::NetworkRequest => request.network_destination.iter().cloned().collect(),
    }
}

/// A plain-language prediction of the action's effect.
fn predicted_side_effect(request: &PolicyRequest) -> String {
    match request.operation {
        OperationKind::ReadFile => "reads the file; no mutation".to_owned(),
        OperationKind::WriteFile => "mutates the workspace file".to_owned(),
        OperationKind::ExecuteCommand => {
            "runs a child process inside the policy-bound workspace".to_owned()
        }
        OperationKind::NetworkRequest => "sends a request to the network destination".to_owned(),
    }
}

/// Deterministic FNV-1a fingerprint. No hash seed, so the value is stable
/// across processes and runs.
fn fingerprint(parts: &[&str]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        // A separator that cannot appear in a path or a rule identifier keeps
        // adjacent fields from colliding.
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::{
        ApprovalChoice, ApprovalContext, ApprovalEventKind, ApprovalExpiryClock,
        ApprovalExpiryError, ApprovalExpiryReason, ApprovalGatePolicyEngine, ApprovalGrant,
        ApprovalIdentity, ApprovalRequest, ApprovalScope, DestructiveActionConfirmationFlow,
    };
    use crate::request::PolicyRequest;
    use crate::risk::RiskClass;
    use crate::sandbox::SandboxProfile;
    use crate::{PolicyEngine, PolicyOutcome};
    use std::time::Duration;

    fn engine() -> PolicyEngine {
        PolicyEngine::new(r"C:\Nirman\sid\p")
    }

    fn gate() -> ApprovalGatePolicyEngine {
        ApprovalGatePolicyEngine::new(engine())
    }

    fn identity() -> ApprovalIdentity {
        ApprovalIdentity::new("task-1", "req-1", r"C:\Nirman\sid\p", 1, 1)
    }

    #[test]
    fn approval_events_are_the_four_canonical_names() {
        let names: Vec<&str> = ApprovalEventKind::ALL
            .iter()
            .map(|kind| kind.as_str())
            .collect();
        assert_eq!(
            names,
            vec![
                "approval_requested",
                "approval_granted",
                "approval_denied",
                "approval_expired"
            ]
        );
    }

    #[test]
    fn expiry_clock_has_the_owner_approved_default_and_range() {
        let default = ApprovalExpiryClock::default();
        assert_eq!(default.hours(), 24);
        assert_eq!(default.limit(), Duration::from_secs(24 * 60 * 60));
        assert_eq!(
            ApprovalExpiryClock::from_hours(1),
            Ok(ApprovalExpiryClock { hours: 1 })
        );
        assert!(ApprovalExpiryClock::from_hours(168).is_ok());
        assert_eq!(
            ApprovalExpiryClock::from_hours(0),
            Err(ApprovalExpiryError::OutOfRange { requested_hours: 0 })
        );
        assert_eq!(
            ApprovalExpiryClock::from_hours(169),
            Err(ApprovalExpiryError::OutOfRange {
                requested_hours: 169
            })
        );
    }

    #[test]
    fn a_routine_action_needs_no_approval() {
        let gated = gate().gate(
            &identity(),
            &PolicyRequest::read_file(r"C:\Nirman\sid\p\app\Main.kt"),
        );
        assert_eq!(gated.outcome(), PolicyOutcome::Allow);
        assert!(!gated.requires_approval());
    }

    #[test]
    fn a_privileged_action_asks_with_a_bound_request() {
        let request = PolicyRequest::write_file(r"C:\Nirman\sid\p\a.txt")
            .with_risk_class(RiskClass::PRIVILEGED)
            .with_worker_role("Android Platform Worker");
        let gated = gate().gate(
            &ApprovalIdentity::new("task-1", "req-1", r"C:\Nirman\sid\p", 7, 3),
            &request,
        );
        assert_eq!(gated.outcome(), PolicyOutcome::Ask);
        let approval = gated.approval().expect("an ask has an approval");
        assert_eq!(approval.binding.worker_role, "Android Platform Worker");
        assert_eq!(approval.binding.workspace_id, r"C:\Nirman\sid\p");
        assert_eq!(approval.binding.policy_rule, "risk.privileged_approval");
        assert_eq!(approval.task_revision, 7);
        assert_eq!(approval.policy_revision, 3);
        assert_eq!(approval.choices, ApprovalChoice::ALL.to_vec());
    }

    #[test]
    fn a_destructive_denial_raises_the_confirmation_path() {
        let request = PolicyRequest::execute("rm -rf build");
        let gated = gate().gate(&identity(), &request);
        assert_eq!(gated.outcome(), PolicyOutcome::Deny);
        assert_eq!(gated.decision.risk_class, RiskClass::HARD_GATED);
        let approval = gated.approval().expect("hard-gated denial is confirmed");
        assert_eq!(approval.policy_outcome, PolicyOutcome::Deny);
    }

    #[test]
    fn a_destructive_ask_in_trusted_local_raises_one_request() {
        let request = PolicyRequest::execute("rm -rf build")
            .with_sandbox_profile(SandboxProfile::TrustedLocal);
        let gated = gate().gate(&identity(), &request);
        assert_eq!(gated.outcome(), PolicyOutcome::Ask);
        assert!(gated.requires_approval());
    }

    #[test]
    fn an_ordinary_denial_raises_no_request() {
        let gated = gate().gate(
            &identity(),
            &PolicyRequest::write_file(r"C:\Windows\System32\evil.dll"),
        );
        assert_eq!(gated.outcome(), PolicyOutcome::Deny);
        assert!(!gated.requires_approval());
    }

    #[test]
    fn the_confirmation_flow_only_confirms_hard_gated_denials() {
        let flow = DestructiveActionConfirmationFlow::new();
        let request = PolicyRequest::execute("rm -rf build");
        let allowed = PolicyEngine::new(r"C:\Nirman\sid\p")
            .with_granted_external_path(r"C:\Nirman")
            .evaluate(&PolicyRequest::read_file(r"C:\Nirman\sid\p\a.txt"));
        let identity = ApprovalIdentity::new("t", "r", "ws", 1, 1);
        assert!(flow.confirm(&identity, &request, &allowed).is_none());

        let denied = engine().evaluate(&request);
        assert!(flow.confirm(&identity, &request, &denied).is_some());
    }

    #[test]
    fn a_grant_is_bound_to_the_exact_context() {
        let request = PolicyRequest::execute("git push origin main")
            .with_sandbox_profile(SandboxProfile::TrustedLocal);
        let gated = gate().gate(
            &ApprovalIdentity::new("task-1", "req-1", r"C:\Nirman\sid\p", 7, 3),
            &request,
        );
        let approval = gated.approval().expect("hard-gated ask");
        let grant = ApprovalGrant::from_choice(approval, ApprovalChoice::ApproveOnce, None)
            .expect("approve-once grants");

        assert!(grant.authorizes(approval, None));
        assert!(gated.grants(&grant, None));

        // A task revision change expires the context, and the grant no longer
        // authorizes a request issued against the newer context.
        let moved = ApprovalContext {
            task_revision: 8,
            ..approval.context()
        };
        assert_eq!(
            approval.expiry(&moved, Duration::ZERO, ApprovalExpiryClock::default()),
            Some(ApprovalExpiryReason::ContextExpiry)
        );
        let mut newer = approval.clone();
        newer.task_revision = 8;
        assert!(!grant.authorizes(&newer, None));
        assert!(grant.authorizes(approval, None));
    }

    #[test]
    fn a_session_grant_requires_and_ends_with_its_session() {
        let request = PolicyRequest::execute("git push origin main")
            .with_sandbox_profile(SandboxProfile::TrustedLocal);
        let approval = gate()
            .gate(&identity(), &request)
            .approval
            .expect("hard-gated ask");

        assert!(
            ApprovalGrant::from_choice(&approval, ApprovalChoice::ApproveForSession, None)
                .is_none()
        );
        let grant =
            ApprovalGrant::from_choice(&approval, ApprovalChoice::ApproveForSession, Some("s-1"))
                .expect("session grant");
        assert_eq!(grant.scope, ApprovalScope::Session);
        assert!(grant.authorizes(&approval, Some("s-1")));
        assert!(!grant.authorizes(&approval, Some("s-2")));
        assert!(!grant.authorizes(&approval, None));
    }

    #[test]
    fn denying_choices_grant_nothing() {
        for choice in [
            ApprovalChoice::DenyOnce,
            ApprovalChoice::DenyTask,
            ApprovalChoice::PauseUntilLater,
        ] {
            assert!(!choice.grants());
            assert_eq!(choice.scope(), None);
        }
    }

    #[test]
    fn fingerprint_is_stable_and_covers_the_binding() {
        let request = PolicyRequest::read_file(r"C:\Nirman\sid\p\a.txt");
        let decision = engine().evaluate(&request);
        let first = ApprovalRequest::from_decision(&identity(), &request, &decision);
        let second = ApprovalRequest::from_decision(
            &ApprovalIdentity::new("task-1", "req-2", r"C:\Nirman\sid\p", 1, 1),
            &request,
            &decision,
        );
        assert_eq!(first.fingerprint(), second.fingerprint());

        let other_worker = ApprovalRequest::from_decision(
            &identity(),
            &request.clone().with_worker_role("Debugging Worker"),
            &decision,
        );
        assert_ne!(first.fingerprint(), other_worker.fingerprint());

        let mut other_workspace = first.clone();
        other_workspace.binding.workspace_id = r"C:\Nirman\sid\q".to_owned();
        assert_ne!(first.fingerprint(), other_workspace.fingerprint());

        let mut other_rule = first.clone();
        other_rule.binding.policy_rule = "path.workspace_write".to_owned();
        assert_ne!(first.fingerprint(), other_rule.fingerprint());
    }

    #[test]
    fn clock_expiry_fires_at_the_limit_not_before() {
        let request = PolicyRequest::read_file(r"C:\Nirman\sid\p\a.txt");
        let decision = engine().evaluate(&request);
        let approval = ApprovalRequest::from_decision(&identity(), &request, &decision);
        let context = approval.context();
        let clock = ApprovalExpiryClock::default();

        assert_eq!(
            approval.expiry(&context, Duration::from_secs(23 * 60 * 60), clock),
            None
        );
        assert_eq!(
            approval.expiry(&context, Duration::from_secs(24 * 60 * 60), clock),
            Some(ApprovalExpiryReason::ClockExpiry)
        );
        assert!(approval.is_pending(&context, Duration::ZERO, clock));
    }
}
