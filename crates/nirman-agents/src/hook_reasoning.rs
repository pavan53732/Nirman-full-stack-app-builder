//! Hook decision reasoning (M14; TA §17; BS §27.4, §23.12).
//!
//! The hook dispatcher is a supervisor component: it subscribes to typed
//! control-plane events, runs configured handlers in a deterministic order,
//! and is the only place a hook can affect an operation. This module is the
//! worker-side reasoning input: it checks that an invocation is complete,
//! classifies it, and derives the disposition the dispatcher may adopt.
//!
//! It never grants a permission and never disables a mandatory hook. The
//! documented rules it encodes:
//!
//! - "Hooks should be classified as blocking or non-blocking" and "an
//!   unclassified hook is treated as blocking" (TA §17; BS §27.4 conformance);
//! - "Hook failures should pause the affected action when the hook is marked
//!   blocking; otherwise, they should be recorded as warnings" (BS §27.4);
//! - "Every hook invocation must have a timeout, permission scope,
//!   correlation ID, and failure policy" (BS §27.4);
//! - "Hooks must be idempotent or include a deduplication key" (TA §17);
//! - "No prompt, instruction, skill, or project file may disable a mandatory
//!   hook" (BS §23.12 conformance; TA §17).

use std::fmt;

use nirman_domain::hooks::HookEvent;

/// How a hook is classified (TA §17).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookClassification {
    /// The hook must complete before the associated action proceeds.
    Blocking,
    /// The hook runs asynchronously and cannot mutate the completed result.
    NonBlocking,
    /// The hook carries no classification.
    Unclassified,
}

impl HookClassification {
    /// The effective classification: an unclassified hook is treated as
    /// blocking, never as non-blocking.
    pub fn effective(self) -> Self {
        match self {
            Self::Unclassified => Self::Blocking,
            other => other,
        }
    }

    /// Whether the hook blocks the associated action.
    pub fn is_blocking(self) -> bool {
        matches!(self.effective(), Self::Blocking)
    }

    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Blocking => "blocking",
            Self::NonBlocking => "non-blocking",
            Self::Unclassified => "unclassified",
        }
    }
}

/// What a hook handler reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookHandlerOutcome {
    /// The handler completed.
    Succeeded,
    /// The handler failed with a diagnostic.
    Failed {
        /// The handler's diagnostic.
        diagnostic: String,
    },
    /// The handler exceeded its timeout.
    TimedOut,
    /// The handler was skipped.
    Skipped,
}

impl HookHandlerOutcome {
    /// The documented token.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed { .. } => "failed",
            Self::TimedOut => "timed_out",
            Self::Skipped => "skipped",
        }
    }

    /// Whether the handler did not complete successfully.
    pub fn is_failure(&self) -> bool {
        !matches!(self, Self::Succeeded)
    }
}

/// The context of one hook invocation, as the dispatcher would supply it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookInvocation {
    /// The canonical hook event of BS §27.4, for example `before_tool`
    /// (`nirman_domain::hooks::HookEvent`).
    pub hook_event: HookEvent,
    /// The declared classification.
    pub classification: HookClassification,
    /// The invocation timeout in milliseconds.
    pub timeout_ms: Option<u64>,
    /// The permission scope the hook may act within.
    pub permission_scope: Vec<String>,
    /// The correlation identity.
    pub correlation_id: String,
    /// Whether the handler is idempotent.
    pub idempotent: bool,
    /// The deduplication key, required when the handler is not idempotent.
    pub deduplication_key: Option<String>,
    /// The declared failure policy token.
    pub failure_policy: Option<String>,
    /// Whether the hook is asking for an approval decision.
    pub requests_approval: bool,
}

impl HookInvocation {
    /// Whether the invocation satisfies the mandatory metadata rule.
    pub fn validate(&self) -> Result<(), HookInvocationDefect> {
        if !self.timeout_ms.is_some_and(|timeout| timeout > 0) {
            return Err(HookInvocationDefect::MissingTimeout);
        }
        if self
            .permission_scope
            .iter()
            .all(|scope| scope.trim().is_empty())
        {
            return Err(HookInvocationDefect::EmptyPermissionScope);
        }
        if self.correlation_id.trim().is_empty() {
            return Err(HookInvocationDefect::EmptyCorrelationId);
        }
        if !self.idempotent
            && !self
                .deduplication_key
                .as_deref()
                .is_some_and(|key| !key.trim().is_empty())
        {
            return Err(HookInvocationDefect::MissingDeduplicationKey);
        }
        if self
            .failure_policy
            .as_deref()
            .is_none_or(|policy| policy.trim().is_empty())
        {
            return Err(HookInvocationDefect::MissingFailurePolicy);
        }
        Ok(())
    }
}

/// Why a hook invocation is incomplete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookInvocationDefect {
    /// No positive timeout was declared.
    MissingTimeout,
    /// The permission scope is empty.
    EmptyPermissionScope,
    /// The correlation identity is empty.
    EmptyCorrelationId,
    /// A non-idempotent handler declared no deduplication key.
    MissingDeduplicationKey,
    /// No failure policy was declared.
    MissingFailurePolicy,
}

impl HookInvocationDefect {
    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MissingTimeout => "missing_timeout",
            Self::EmptyPermissionScope => "empty_permission_scope",
            Self::EmptyCorrelationId => "empty_correlation_id",
            Self::MissingDeduplicationKey => "missing_deduplication_key",
            Self::MissingFailurePolicy => "missing_failure_policy",
        }
    }
}

impl fmt::Display for HookInvocationDefect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingTimeout => formatter.write_str("no positive timeout is declared"),
            Self::EmptyPermissionScope => formatter.write_str("the permission scope is empty"),
            Self::EmptyCorrelationId => formatter.write_str("the correlation identity is empty"),
            Self::MissingDeduplicationKey => {
                formatter.write_str("a non-idempotent hook declares no deduplication key")
            }
            Self::MissingFailurePolicy => formatter.write_str("no failure policy is declared"),
        }
    }
}

impl std::error::Error for HookInvocationDefect {}

/// What the dispatcher may do with the associated action.
///
/// There is deliberately no variant that grants a permission, bypasses policy,
/// or disables a hook: a hook can only proceed, pause, warn, or ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookDisposition {
    /// The action may proceed.
    Proceed,
    /// The action is paused until the hook resolves.
    Pause,
    /// The failure is recorded as a warning and the action proceeds.
    Warn,
    /// An approval decision is requested from the policy authority.
    RequestApproval,
}

impl HookDisposition {
    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Proceed => "proceed",
            Self::Pause => "pause",
            Self::Warn => "warn",
            Self::RequestApproval => "request_approval",
        }
    }
}

/// The reasoned disposition for one hook outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookDecision {
    /// The hook event.
    pub hook_event: HookEvent,
    /// The declared classification.
    pub classification: HookClassification,
    /// The classification actually applied (unclassified becomes blocking).
    pub effective_classification: HookClassification,
    /// The handler outcome.
    pub outcome: HookHandlerOutcome,
    /// The disposition.
    pub disposition: HookDisposition,
    /// Why this disposition was chosen.
    pub rationale: String,
}

impl HookDecision {
    /// Reason from an invocation and its handler outcome.
    ///
    /// The blocking rule is applied from the *effective* classification, so a
    /// missing classification can only make a hook stricter. A failure policy
    /// is mandatory metadata but never overrides that rule.
    pub fn reason(invocation: &HookInvocation, outcome: HookHandlerOutcome) -> Self {
        let effective = invocation.classification.effective();
        let (disposition, rationale) = if invocation.requests_approval && !outcome.is_failure() {
            (
                HookDisposition::RequestApproval,
                "the hook requests an approval decision; the policy authority decides".to_owned(),
            )
        } else if effective.is_blocking() {
            if outcome.is_failure() {
                (
                    HookDisposition::Pause,
                    format!(
                        "the blocking hook did not succeed ({}); the action is paused",
                        outcome.as_str()
                    ),
                )
            } else {
                (
                    HookDisposition::Proceed,
                    "the blocking hook succeeded".to_owned(),
                )
            }
        } else if outcome.is_failure() {
            (
                HookDisposition::Warn,
                format!(
                    "the non-blocking hook did not succeed ({}); the failure is a warning",
                    outcome.as_str()
                ),
            )
        } else {
            (
                HookDisposition::Proceed,
                "the non-blocking hook succeeded".to_owned(),
            )
        };
        Self {
            hook_event: invocation.hook_event,
            classification: invocation.classification,
            effective_classification: effective,
            outcome,
            disposition,
            rationale,
        }
    }

    /// A hook decision never grants a permission. This is a structural
    /// invariant of the type, not a field a caller can set.
    pub fn grants_permission(&self) -> bool {
        false
    }

    /// A hook decision never bypasses the policy gate.
    pub fn bypasses_policy(&self) -> bool {
        false
    }

    /// A hook decision never disables a mandatory hook.
    pub fn disables_mandatory_hook(&self) -> bool {
        false
    }
}

/// Where a request to override a hook came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookOverrideSource {
    /// Model output.
    ModelOutput,
    /// A prompt.
    Prompt,
    /// An instruction.
    Instruction,
    /// A skill.
    Skill,
    /// A project file.
    ProjectFile,
}

impl HookOverrideSource {
    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ModelOutput => "model_output",
            Self::Prompt => "prompt",
            Self::Instruction => "instruction",
            Self::Skill => "skill",
            Self::ProjectFile => "project_file",
        }
    }
}

/// A request to override or disable a hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookOverrideRequest {
    /// The hook event.
    pub hook_event: HookEvent,
    /// Who is asking.
    pub source: HookOverrideSource,
    /// Whether the request would disable a mandatory hook.
    pub disables_mandatory_hook: bool,
}

/// What reasoning concluded about an override request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookOverrideOutcome {
    /// The request is recorded but changes nothing by itself.
    Recorded,
    /// The request is denied because a mandatory hook cannot be disabled.
    Denied,
}

impl HookOverrideOutcome {
    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recorded => "recorded",
            Self::Denied => "denied",
        }
    }
}

impl HookOverrideRequest {
    /// Reason about the request.
    ///
    /// No source may disable a mandatory hook, so source never changes a
    /// denial; it is retained only for the audit record.
    pub fn evaluate(&self) -> HookOverrideOutcome {
        if self.disables_mandatory_hook {
            HookOverrideOutcome::Denied
        } else {
            HookOverrideOutcome::Recorded
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invocation(classification: HookClassification) -> HookInvocation {
        HookInvocation {
            hook_event: HookEvent::BeforeTool,
            classification,
            timeout_ms: Some(5_000),
            permission_scope: vec!["workspace_read".to_owned()],
            correlation_id: "corr-1".to_owned(),
            idempotent: true,
            deduplication_key: None,
            failure_policy: Some("pause".to_owned()),
            requests_approval: false,
        }
    }

    #[test]
    fn an_unclassified_hook_is_treated_as_blocking() {
        assert_eq!(
            HookClassification::Unclassified.effective(),
            HookClassification::Blocking
        );
        assert!(HookClassification::Unclassified.is_blocking());
        assert!(!HookClassification::NonBlocking.is_blocking());
    }

    #[test]
    fn a_blocking_failure_pauses_and_a_non_blocking_failure_warns() {
        let failed = HookHandlerOutcome::Failed {
            diagnostic: "policy path is protected".to_owned(),
        };
        let blocking =
            HookDecision::reason(&invocation(HookClassification::Blocking), failed.clone());
        assert_eq!(blocking.disposition, HookDisposition::Pause);

        let non_blocking =
            HookDecision::reason(&invocation(HookClassification::NonBlocking), failed.clone());
        assert_eq!(non_blocking.disposition, HookDisposition::Warn);

        let unclassified =
            HookDecision::reason(&invocation(HookClassification::Unclassified), failed);
        assert_eq!(unclassified.disposition, HookDisposition::Pause);
        assert_eq!(
            unclassified.effective_classification,
            HookClassification::Blocking
        );
    }

    #[test]
    fn a_timeout_and_a_skip_are_failures() {
        for outcome in [HookHandlerOutcome::TimedOut, HookHandlerOutcome::Skipped] {
            let decision = HookDecision::reason(&invocation(HookClassification::Blocking), outcome);
            assert_eq!(decision.disposition, HookDisposition::Pause);
        }
    }

    #[test]
    fn an_approval_request_is_never_a_grant() {
        let mut value = invocation(HookClassification::Blocking);
        value.requests_approval = true;
        let decision = HookDecision::reason(&value, HookHandlerOutcome::Succeeded);
        assert_eq!(decision.disposition, HookDisposition::RequestApproval);
        assert!(!decision.grants_permission());
        assert!(!decision.bypasses_policy());
        assert!(!decision.disables_mandatory_hook());
    }

    #[test]
    fn required_invocation_metadata_is_checked() {
        assert_eq!(invocation(HookClassification::Blocking).validate(), Ok(()));

        let mut value = invocation(HookClassification::Blocking);
        value.timeout_ms = None;
        assert_eq!(value.validate(), Err(HookInvocationDefect::MissingTimeout));

        let mut value = invocation(HookClassification::Blocking);
        value.timeout_ms = Some(0);
        assert_eq!(value.validate(), Err(HookInvocationDefect::MissingTimeout));

        let mut value = invocation(HookClassification::Blocking);
        value.permission_scope.clear();
        assert_eq!(
            value.validate(),
            Err(HookInvocationDefect::EmptyPermissionScope)
        );

        let mut value = invocation(HookClassification::Blocking);
        value.correlation_id.clear();
        assert_eq!(
            value.validate(),
            Err(HookInvocationDefect::EmptyCorrelationId)
        );

        let mut value = invocation(HookClassification::Blocking);
        value.failure_policy = None;
        assert_eq!(
            value.validate(),
            Err(HookInvocationDefect::MissingFailurePolicy)
        );
    }

    #[test]
    fn a_non_idempotent_hook_needs_a_deduplication_key() {
        let mut value = invocation(HookClassification::Blocking);
        value.idempotent = false;
        assert_eq!(
            value.validate(),
            Err(HookInvocationDefect::MissingDeduplicationKey)
        );
        value.deduplication_key = Some("dedup-1".to_owned());
        assert_eq!(value.validate(), Ok(()));
    }

    #[test]
    fn no_source_can_disable_a_mandatory_hook() {
        for source in [
            HookOverrideSource::ModelOutput,
            HookOverrideSource::Prompt,
            HookOverrideSource::Instruction,
            HookOverrideSource::Skill,
            HookOverrideSource::ProjectFile,
        ] {
            let request = HookOverrideRequest {
                hook_event: HookEvent::BeforeTool,
                source,
                disables_mandatory_hook: true,
            };
            assert_eq!(
                request.evaluate(),
                HookOverrideOutcome::Denied,
                "{source:?}"
            );
        }
        let ordinary = HookOverrideRequest {
            hook_event: HookEvent::AfterTool,
            source: HookOverrideSource::ProjectFile,
            disables_mandatory_hook: false,
        };
        assert_eq!(ordinary.evaluate(), HookOverrideOutcome::Recorded);
    }
}
