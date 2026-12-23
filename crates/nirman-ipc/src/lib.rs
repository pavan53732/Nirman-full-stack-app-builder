//! `nirman-ipc` — `UICommandEnvelope`, `UIResponseEnvelope`,
//! `UIErrorEnvelope`, `EventSubscription`, `command_registry()` and the
//! named-pipe `SupervisorConnection` protocol (TA §57.1, §57.3).
//!
//! This is the only crate the C#/.NET host binds to.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The IPC schema version carried by every command and response.
pub const SCHEMA_VERSION: u32 = 1;

/// The base pipe name, relative to the user scope.
///
/// TA §57.3: the production name is derived from the installation identity and
/// the user's session and published in the supervisor's per-user discovery
/// record. This constant is only the record's default and the test fixture; it
/// is never the production name by itself and is never supplied by a caller.
pub const SUPERVISOR_PIPE_NAME: &str = "nirman-supervisor";

/// The transaction domain a command runs in (build spec §76.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TransactionDomain {
    /// Local ledger and workspace state.
    Local,
    /// Emulator and device state.
    Device,
    /// A single execution that may run in either the local or the device
    /// domain (`validation.run`, build spec §76.1 / TA §36.5). The runtime
    /// resolves exactly one physical domain per execution and records which.
    LocalOrDevice,
    /// An externally visible effect with idempotency and reconciliation.
    External,
}

/// One admitted command kind and its contract (build spec §76.1).
///
/// Every one of the fourteen canonical §76.1 registry fields is carried here:
/// `commandKind`, `requestSchemaRef`, `responseSchemaRef`, `requiredAuthority`,
/// `requiredCapability`, `projectScope`, `transactionDomain`,
/// `idempotencyPolicy`, `timeoutPolicy`, `cancellationPolicy`,
/// `emittedEventTypes`, `projectionEffects`, `errorCodes`, and
/// `sensitiveFields`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    /// The canonical command kind.
    pub kind: &'static str,
    /// The request schema the command accepts.
    pub request_schema_ref: &'static str,
    /// The response schema the command returns.
    pub response_schema_ref: &'static str,
    /// The authority that owns the decision.
    pub required_authority: &'static str,
    /// The registered product capability the command serves (build spec §5.7).
    pub required_capability: &'static str,
    /// The scope the command is admitted in.
    pub project_scope: &'static str,
    /// The transaction domain.
    pub domain: TransactionDomain,
    /// The idempotency policy the envelope must satisfy.
    pub idempotency_policy: &'static str,
    /// The deadline policy the command runs under.
    pub timeout_policy: &'static str,
    /// Whether the command may be cancelled in flight.
    pub cancellation_policy: &'static str,
    /// The durable event types the command can emit.
    pub emitted_event_types: &'static [&'static str],
    /// The projection the command changes (`projectionEffects`, build spec §76.1).
    pub projection_effects: &'static str,
    /// The typed error codes the command can return.
    pub error_codes: &'static [UIErrorCode],
    /// The fields whose values follow the §76.2 sensitive-field policy.
    pub sensitive_fields: &'static [&'static str],
}

/// The complete registry of thirty-five canonical command kinds (build spec
/// §76.1). A command outside this list is rejected before a domain transaction
/// begins.
pub const COMMAND_REGISTRY: [CommandSpec; 35] = [
    CommandSpec {
        kind: "project.open",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Workspace and policy authority",
        required_capability: "CAP.ANDROID.FRONTEND_CONTROL_PLANE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "OPTIONAL_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.project_open"],
        projection_effects: "Project and health projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "task.start",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Lifecycle, policy, and capability authority",
        required_capability: "CAP.ANDROID.GENERATE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.task_start"],
        projection_effects: "Task and worker projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "task.cancel",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Lifecycle authority",
        required_capability: "CAP.ANDROID.LIVE_STEER",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.task_cancel"],
        projection_effects: "Cancellation and recovery projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "task.resume",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Lifecycle and recovery authority",
        required_capability: "CAP.ANDROID.BACKGROUND_CONTINUITY",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.task_resume"],
        projection_effects: "Task and continuation projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "conversation.continue",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Conversation resolver and lifecycle authority",
        required_capability: "CAP.ANDROID.LONG_HORIZON",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.conversation_continue"],
        projection_effects: "Conversation, rebase, and continuation projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "decision.resolve",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Policy and permission authority",
        required_capability: "CAP.ANDROID.FRONTEND_CONTROL_PLANE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.decision_resolve"],
        projection_effects: "Approval decision and action-center projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
            UIErrorCode::InvalidTransition,
        ],
        sensitive_fields: &["policyContextRef", "credentialReference"],
    },
    CommandSpec {
        kind: "task.submit_instruction",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Lifecycle authority",
        required_capability: "CAP.ANDROID.GENERATE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.task_submit_instruction"],
        projection_effects: "Task and instruction projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "task.pause",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Lifecycle authority",
        required_capability: "CAP.ANDROID.LIVE_STEER",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.task_pause"],
        projection_effects: "Task projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "connection.reconnect",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Recovery authority",
        required_capability: "CAP.ANDROID.BACKGROUND_CONTINUITY",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "OPTIONAL_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.connection_reconnect"],
        projection_effects: "Continuity projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "workspace.apply_patch",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Workspace, reconciliation, and policy authority",
        required_capability: "CAP.ANDROID.USER_COEDIT",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.workspace_apply_patch"],
        projection_effects: "Revision and diff projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "preview.start",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Preview and lifecycle authority",
        required_capability: "CAP.ANDROID.LIVE_PREVIEW",
        project_scope: "PROJECT",
        domain: TransactionDomain::Device,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.preview_start"],
        projection_effects: "Preview candidate projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
            UIErrorCode::Unavailable,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "preview.stop",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Lifecycle authority",
        required_capability: "CAP.ANDROID.LIVE_PREVIEW",
        project_scope: "PROJECT",
        domain: TransactionDomain::Device,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.preview_stop"],
        projection_effects: "Preview lifecycle projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
            UIErrorCode::Unavailable,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "preview.promote",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Preview promotion and evidence authority",
        required_capability: "CAP.ANDROID.LIVE_PREVIEW",
        project_scope: "PROJECT",
        domain: TransactionDomain::Device,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.preview_promote"],
        projection_effects: "Promotion decision projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
            UIErrorCode::Unavailable,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "validation.run",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Verification and policy authority",
        required_capability: "CAP.ANDROID.E2E_VERIFY",
        project_scope: "PROJECT",
        domain: TransactionDomain::LocalOrDevice,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.validation_run"],
        projection_effects: "Validation and evidence projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "artifact.build",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Toolchain and artifact authority",
        required_capability: "CAP.ANDROID.APK_DELIVERY",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.artifact_build"],
        projection_effects: "Build and artifact projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &["signingIdentityRef", "destinationPath"],
    },
    CommandSpec {
        kind: "artifact.export",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Artifact and external-effect authority",
        required_capability: "CAP.ANDROID.APK_DELIVERY",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.artifact_export"],
        projection_effects: "Delivery and export projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &["signingIdentityRef", "destinationPath"],
    },
    CommandSpec {
        kind: "provider.test",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Provider and credential policy authority",
        required_capability: "CAP.ANDROID.FRONTEND_CONTROL_PLANE",
        project_scope: "PROJECT",
        domain: TransactionDomain::External,
        idempotency_policy: "OPTIONAL_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.provider_test"],
        projection_effects: "Provider operationality projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
            UIErrorCode::Unavailable,
        ],
        sensitive_fields: &["credentialReference", "baseUrl"],
    },
    CommandSpec {
        kind: "provider.execute",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Provider bridge authority",
        required_capability: "CAP.ANDROID.GENERATE",
        project_scope: "PROJECT",
        domain: TransactionDomain::External,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.provider_execute"],
        projection_effects: "Provider execution projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
            UIErrorCode::Unavailable,
        ],
        sensitive_fields: &["credentialReference", "baseUrl"],
    },
    CommandSpec {
        kind: "settings.update_provider",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Credential and policy authority",
        required_capability: "CAP.ANDROID.FRONTEND_CONTROL_PLANE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.settings_update_provider"],
        projection_effects: "Settings and provider projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &["credentialReference", "baseUrl"],
    },
    CommandSpec {
        kind: "android.construction.create",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Construction contract authority",
        required_capability: "CAP.ANDROID.GENERATE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.android_construction_create"],
        projection_effects: "Android construction contract projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "android.toolchain.preflight",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Toolchain authority",
        required_capability: "CAP.ANDROID.GENERATE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.android_toolchain_preflight"],
        projection_effects: "Android toolchain and environment projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
            UIErrorCode::Unavailable,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "android.requirements.evaluate",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Android requirement authority",
        required_capability: "CAP.ANDROID.GENERATE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.android_requirements_evaluate"],
        projection_effects: "Android requirement manifest and repair-selection projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "android.synthesis.build",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Android synthesis authority",
        required_capability: "CAP.ANDROID.GENERATE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.android_synthesis_build"],
        projection_effects: "Android synthesis and build provenance projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "android.project.scaffold",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Android synthesis authority",
        required_capability: "CAP.ANDROID.GENERATE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.android_project_scaffold"],
        projection_effects: "Android project workspace and revision projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "agent.loop.run",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Lifecycle authority",
        required_capability: "CAP.ANDROID.GENERATE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["event.agent_loop_run"],
        projection_effects: "Agent loop record and build projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Cancelled,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "worker.task.claim",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Worker coordination authority",
        required_capability: "CAP.ANDROID.PARALLEL",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.worker_task_claim"],
        projection_effects: "Worker lease and coordination projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "worker.handoff.submit",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Worker coordination authority",
        required_capability: "CAP.ANDROID.PARALLEL",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.worker_handoff_submit"],
        projection_effects: "Worker handoff projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "worker.handoff.acknowledge",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Worker coordination authority",
        required_capability: "CAP.ANDROID.PARALLEL",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.worker_handoff_acknowledge"],
        projection_effects: "Worker handoff acknowledgement projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "worker.reconcile",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Worker coordination authority",
        required_capability: "CAP.ANDROID.PARALLEL",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.worker_reconcile"],
        projection_effects: "Transactional integration checkpoint projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "worker.step",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Worker execution authority",
        required_capability: "CAP.ANDROID.PARALLEL",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "NON_CANCELLABLE",
        emitted_event_types: &["event.worker_step"],
        projection_effects: "Single-worker stage and evidence projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::StaleProjection,
            UIErrorCode::IdempotencyConflict,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Timeout,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "terminal.open",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Terminal supervisor authority",
        required_capability: "CAP.WORKSPACE.EXECUTE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["terminal.opened"],
        projection_effects: "Terminal session projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::UnknownCommand,
            UIErrorCode::PermissionDenied,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Unavailable,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "terminal.input",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Terminal supervisor authority",
        required_capability: "CAP.WORKSPACE.EXECUTE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["terminal.input"],
        projection_effects: "Terminal input acknowledgement projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::PermissionDenied,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Unavailable,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "terminal.output",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Terminal supervisor authority",
        required_capability: "CAP.WORKSPACE.EXECUTE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["terminal.output"],
        projection_effects: "Sequenced terminal output projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::PermissionDenied,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Unavailable,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "terminal.resize",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Terminal supervisor authority",
        required_capability: "CAP.WORKSPACE.EXECUTE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["terminal.resized"],
        projection_effects: "Terminal geometry projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::PermissionDenied,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Unavailable,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
    CommandSpec {
        kind: "terminal.close",
        request_schema_ref: "UICommandEnvelope",
        response_schema_ref: "UIResponseEnvelope",
        required_authority: "Terminal supervisor authority",
        required_capability: "CAP.WORKSPACE.EXECUTE",
        project_scope: "PROJECT",
        domain: TransactionDomain::Local,
        idempotency_policy: "REQUIRES_IDEMPOTENCY_KEY",
        timeout_policy: "COMMAND_DEADLINE",
        cancellation_policy: "CANCELLABLE",
        emitted_event_types: &["terminal.closed"],
        projection_effects: "Terminal closed session projection",
        error_codes: &[
            UIErrorCode::SchemaMismatch,
            UIErrorCode::ProjectScopeRejected,
            UIErrorCode::PermissionDenied,
            UIErrorCode::InvalidPayload,
            UIErrorCode::Unavailable,
            UIErrorCode::Internal,
        ],
        sensitive_fields: &[],
    },
];

/// The `UICommandRegistry` mirror required by build spec §76.1 and
/// technical architecture §57.1: the complete set of thirty-five canonical
/// command kinds admitted at the authenticated frontend boundary.
pub fn command_registry() -> &'static [CommandSpec] {
    &COMMAND_REGISTRY
}

/// Look up a command kind. The four lifecycle UI aliases resolve to their
/// canonical kinds and create no extra registry entry.
pub fn resolve_command_kind(kind: &str) -> Option<&'static CommandSpec> {
    let canonical = match kind {
        "PauseTask" => "task.pause",
        "CancelTask" => "task.cancel",
        "ResumeTask" => "task.resume",
        "SubmitInstruction" => "task.submit_instruction",
        other => other,
    };
    COMMAND_REGISTRY.iter().find(|s| s.kind == canonical)
}

/// The authenticated command envelope (build spec §76.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UICommandEnvelope {
    /// Schema version of this envelope.
    pub schema_version: u32,
    /// Authenticated installation identity.
    pub installation_id: String,
    /// User scope.
    pub user_scope: String,
    /// Project scope.
    pub project_scope: String,
    /// The command kind.
    pub command_kind: String,
    /// The command payload.
    pub payload: Value,
    /// The projection revision the caller expects.
    pub expected_projection_revision: u64,
    /// Idempotency key for a retry-safe command.
    pub idempotency_key: Option<String>,
    /// Correlation identity.
    pub correlation_id: String,
    /// Causation identity.
    pub causation_id: Option<String>,
    /// Sensitive-field policy name.
    pub sensitive_field_policy: String,
}

impl UICommandEnvelope {
    /// Reject an unsupported envelope schema version.
    ///
    /// TA §57.3: "A protocol-version mismatch is refused with a typed error
    /// rather than negotiated downward." TA §81.1 requires the version check
    /// before a use case is invoked.
    pub fn check_schema_version(&self) -> Result<(), UIErrorCode> {
        if self.schema_version == SCHEMA_VERSION {
            Ok(())
        } else {
            Err(UIErrorCode::SchemaMismatch)
        }
    }

    /// Resolve this envelope's command kind in the authenticated registry.
    ///
    /// Build spec §76.1: "Commands not listed are rejected before a domain
    /// transaction begins." The four lifecycle UI aliases resolve to their
    /// canonical kinds and create no extra registry entry.
    pub fn check_command_kind(&self) -> Result<&'static CommandSpec, UIErrorCode> {
        resolve_command_kind(&self.command_kind).ok_or(UIErrorCode::UnknownCommand)
    }
}

/// The command response status (SCHEMAS §1.41).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UIResponseStatus {
    /// The command was admitted and is executing.
    Accepted,
    /// The command completed.
    Completed,
    /// The command was rejected.
    Rejected,
    /// The command duplicated an already answered request.
    Duplicate,
    /// The command was rejected because its projection was stale.
    Stale,
    /// The command was cancelled.
    Cancelled,
    /// The command failed.
    Failed,
}

/// A contiguous range of durable events (SCHEMAS §1.41 `eventRangeOptional`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventRange {
    /// The first sequence in the range, inclusive.
    pub from_sequence: u64,
    /// The last sequence in the range, inclusive.
    pub to_sequence: u64,
}

/// The successful response envelope (build spec §76.2, SCHEMAS §1.41).
///
/// The field list is the canonical one. `resultRefOptional` is untyped by the
/// canonical schema: this build has no out-of-band result store, so the
/// reference carries the typed command result inline and a consumer resolves
/// it as that result object. `projectionSnapshotRefOptional` names the
/// project projection the response was computed against.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UIResponseEnvelope {
    /// Identity of this response.
    pub response_id: String,
    /// The command this response answers.
    pub command_id: String,
    /// Correlation identity carried through from the command.
    pub correlation_id: String,
    /// Causation identity, when the command named one.
    pub causation_id: Option<String>,
    /// The project the command ran against.
    pub project_id: String,
    /// The task the command addressed, when it addressed one.
    pub task_id_optional: Option<String>,
    /// The command outcome status.
    pub status: UIResponseStatus,
    /// Reference to the result schema, when one is declared.
    pub result_schema_ref_optional: Option<String>,
    /// The command result reference (see the type documentation).
    pub result_ref_optional: Option<Value>,
    /// Reference to the projection snapshot the response was computed against.
    pub projection_snapshot_ref_optional: Option<String>,
    /// The durable event range the command produced, when it produced events.
    pub event_range_optional: Option<EventRange>,
    /// Reference to the authority decision that admitted the command.
    pub authority_decision_ref: String,
    /// Reference to a protected diagnostic artifact, when one exists.
    pub diagnostic_ref_optional: Option<String>,
    /// When the response was created.
    pub created_at: String,
}

/// The error category of the frontend boundary (SCHEMAS §1.42).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UIErrorCategory {
    /// Authentication failed.
    Authentication,
    /// A policy authority denied the command.
    Authorization,
    /// The command is outside the authenticated project scope.
    Scope,
    /// The envelope or payload is invalid.
    Validation,
    /// The expected projection revision is stale.
    StaleProjection,
    /// The idempotency key was reused with a different request.
    Idempotency,
    /// The named record does not exist.
    NotFound,
    /// The request conflicts with durable state.
    Conflict,
    /// The runtime environment is not ready.
    Environment,
    /// The provider failed.
    Provider,
    /// The device or emulator failed.
    Device,
    /// The command timed out.
    Timeout,
    /// The command was cancelled.
    Cancellation,
    /// A dependency is unavailable.
    Unavailable,
    /// An unexpected internal failure.
    Internal,
}

/// The typed error envelope (build spec §76.2, SCHEMAS §1.42).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UIErrorEnvelope {
    /// Identity of this error.
    pub error_id: String,
    /// The command this error answers.
    pub command_id: String,
    /// Correlation identity carried through from the command.
    pub correlation_id: String,
    /// Causation identity, when the command named one.
    pub causation_id: Option<String>,
    /// The stable error code.
    pub code: UIErrorCode,
    /// The error category.
    pub category: UIErrorCategory,
    /// A safe message. Never a stack trace, a key, or raw command output.
    pub safe_message: String,
    /// Whether the caller may retry with the same idempotency key.
    pub retryable: bool,
    /// A provider-requested retry delay in milliseconds, when one is known.
    pub retry_after_optional: Option<u64>,
    /// The recovery action the caller should take, when one is known.
    pub recovery_action_optional: Option<String>,
    /// Reference to a protected diagnostic artifact, empty when none exists.
    pub diagnostic_ref: String,
    /// Reference to the authority decision that rejected the command.
    pub authority_decision_ref: String,
    /// Whether sensitive data was omitted from this envelope.
    pub sensitive_data_omitted: bool,
    /// When the error was created.
    pub created_at: String,
}

/// The stable error codes of the frontend boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UIErrorCode {
    /// The envelope schema version is not supported.
    SchemaMismatch,
    /// Authentication failed.
    AuthenticationFailed,
    /// The command is outside the authenticated project scope.
    ProjectScopeRejected,
    /// The command kind is not registered.
    UnknownCommand,
    /// A policy authority denied the command.
    PermissionDenied,
    /// The expected projection revision is stale.
    StaleProjection,
    /// The idempotency key was reused with a different request.
    IdempotencyConflict,
    /// The command timed out.
    Timeout,
    /// The command was cancelled.
    Cancelled,
    /// The event stream has a gap; replay is required.
    ReplayGap,
    /// The command payload is invalid.
    InvalidPayload,
    /// The task state does not permit the command.
    InvalidTransition,
    /// The supervisor is not ready.
    Unavailable,
    /// An unexpected internal failure.
    Internal,
}

impl UIErrorCode {
    /// The canonical category of this error code (SCHEMAS §1.42).
    pub fn category(self) -> UIErrorCategory {
        match self {
            Self::SchemaMismatch | Self::UnknownCommand | Self::InvalidPayload => {
                UIErrorCategory::Validation
            }
            Self::AuthenticationFailed => UIErrorCategory::Authentication,
            Self::ProjectScopeRejected => UIErrorCategory::Scope,
            Self::PermissionDenied => UIErrorCategory::Authorization,
            Self::StaleProjection => UIErrorCategory::StaleProjection,
            Self::IdempotencyConflict => UIErrorCategory::Idempotency,
            Self::Timeout => UIErrorCategory::Timeout,
            Self::Cancelled => UIErrorCategory::Cancellation,
            Self::ReplayGap | Self::InvalidTransition => UIErrorCategory::Conflict,
            Self::Unavailable => UIErrorCategory::Unavailable,
            Self::Internal => UIErrorCategory::Internal,
        }
    }
}

/// The lifecycle status of an event subscription (SCHEMAS §1.43).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EventSubscriptionStatus {
    /// The subscription was requested.
    Requested,
    /// The subscription is delivering.
    Active,
    /// The subscription is paused.
    Paused,
    /// The subscription detected a sequence gap.
    Gap,
    /// The subscription is closed.
    Closed,
}

/// The event subscription request (build spec §76.3, SCHEMAS §1.43).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventSubscription {
    /// Identity of this subscription.
    pub subscription_id: String,
    /// The connection this subscription belongs to.
    pub connection_id: String,
    /// The project to subscribe to.
    pub project_id: String,
    /// The task to subscribe to, when the subscription is task-scoped.
    pub task_id_optional: Option<String>,
    /// Replay events at or after this sequence.
    pub from_event_sequence: u64,
    /// The snapshot revision the subscription starts from, when known.
    pub snapshot_revision_optional: Option<u64>,
    /// The projection kinds the subscriber wants.
    pub requested_projection_kinds: Vec<String>,
    /// The highest contiguous sequence the subscriber acknowledged.
    pub acknowledged_event_sequence: u64,
    /// The heartbeat interval in milliseconds.
    pub heartbeat_interval: u64,
    /// The maximum events per batch.
    pub max_batch_size: u32,
    /// The backpressure policy name.
    pub backpressure_policy: String,
    /// The subscription status.
    pub status: EventSubscriptionStatus,
}

impl EventSubscription {
    /// Advance the acknowledged cursor to `sequence`.
    ///
    /// Build spec §76.3: the UI acknowledges the highest contiguous sequence
    /// and duplicate acknowledgements are harmless. The cursor never
    /// regresses; the return value says whether this acknowledgement advanced
    /// it.
    pub fn acknowledge(&mut self, sequence: u64) -> bool {
        if sequence > self.acknowledged_event_sequence {
            self.acknowledged_event_sequence = sequence;
            true
        } else {
            false
        }
    }

    /// Whether `next_sequence` leaves a gap the UI cannot fill from local
    /// state.
    ///
    /// Build spec §76.3: a sequence gap pauses projection advancement and
    /// returns a typed recovery response; the UI cannot fill the gap from
    /// local state.
    pub fn is_gap(&self, next_sequence: u64) -> bool {
        next_sequence > self.acknowledged_event_sequence.saturating_add(1)
    }
}

/// The durable record of one authenticated frontend connection
/// (SCHEMAS §2.135; TA §57.3).
///
/// The canonical block states these field names in snake_case, so this record
/// keeps them exactly, unlike the camelCase blocks of the envelopes above.
/// The handshake binds the identity fields, and a `protocol_version` mismatch
/// is refused rather than negotiated downward (TA §57.3).
///
/// `heartbeat_state`, `supervisor_health`, and `reconnect_policy` have no
/// canonical value vocabulary in the corpus; they carry their durable text
/// values rather than an invented enumeration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupervisorConnection {
    /// The supervisor-issued connection identity.
    pub connection_id: String,
    /// The UI instance this connection belongs to.
    pub ui_instance_id: String,
    /// The supervisor instance that accepted the connection.
    pub supervisor_instance_id: String,
    /// The protocol version the handshake presented.
    pub protocol_version: u32,
    /// The installation identity read from the installation's discovery
    /// record, never a caller-supplied value.
    pub installation_identity: String,
    /// The authenticated user scope.
    pub authenticated_user_scope: String,
    /// The project scope the connection is entitled to.
    pub project_scope: String,
    /// The last durable event sequence the client holds.
    pub last_event_sequence: u64,
    /// The heartbeat state.
    pub heartbeat_state: String,
    /// The supervisor health.
    pub supervisor_health: String,
    /// The reconnect policy.
    pub reconnect_policy: String,
}

impl SupervisorConnection {
    /// Refuse a protocol version that is not the expected one.
    ///
    /// TA §57.3: "A protocol-version mismatch is refused with a typed error
    /// rather than negotiated downward."
    pub fn check_protocol_version(&self, expected: u32) -> Result<(), UIErrorCode> {
        if self.protocol_version == expected {
            Ok(())
        } else {
            Err(UIErrorCode::SchemaMismatch)
        }
    }
}

/// One of the twenty-one canonical worker roles (ADR-049, amended by ADR-227).
///
/// The canonical spelling of a role is its registry display name, which
/// [`WorkerRole::as_str`] returns. [`WorkerRole::parse`] accepts exactly those
/// names and rejects every other string, so a legacy label such as
/// `IMPLEMENTATION_WORKER` can never silently stand in for a registered role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkerRole {
    /// Goal decomposition, routing, and synthesis.
    PrimaryOrchestrator,
    /// Repository-wide read-only search.
    RepositoryScout,
    /// Requirement elicitation and planning.
    RequirementsPlanner,
    /// Architecture and interface design.
    ArchitectureWorker,
    /// User-interface implementation.
    UiWorker,
    /// Android data layer and integrations.
    AndroidDataAndIntegrationWorker,
    /// Test authoring and quality assurance.
    TestAndQaWorker,
    /// Failure diagnosis and repair.
    DebuggingWorker,
    /// Security review.
    SecurityWorker,
    /// Visual and accessibility review.
    VisualQaWorker,
    /// Performance analysis.
    PerformanceWorker,
    /// Documentation authoring.
    DocumentationWorker,
    /// Release preparation.
    ReleaseWorker,
    /// Reconciliation of concurrent work.
    ReconciliationWorker,
    /// Emulator install, launch, and scenario driving.
    EmulatorDriverWorker,
    /// Read-only root-cause localization.
    DiagnosticWorker,
    /// Product copy, localization, and accessibility text.
    ContentWorker,
    /// Contract-double authoring and conformance.
    IntegrationDoubleWorker,
    /// Read-only adversarial review.
    CriticWorker,
    /// Android platform APIs, tooling, and diagnostics.
    AndroidPlatformWorker,
    /// The supporting backend/service layer.
    BackendAndServiceEngineeringWorker,
}

impl WorkerRole {
    /// Every canonical role.
    pub const ALL: [WorkerRole; 21] = [
        WorkerRole::PrimaryOrchestrator,
        WorkerRole::RepositoryScout,
        WorkerRole::RequirementsPlanner,
        WorkerRole::ArchitectureWorker,
        WorkerRole::UiWorker,
        WorkerRole::AndroidDataAndIntegrationWorker,
        WorkerRole::TestAndQaWorker,
        WorkerRole::DebuggingWorker,
        WorkerRole::SecurityWorker,
        WorkerRole::VisualQaWorker,
        WorkerRole::PerformanceWorker,
        WorkerRole::DocumentationWorker,
        WorkerRole::ReleaseWorker,
        WorkerRole::ReconciliationWorker,
        WorkerRole::EmulatorDriverWorker,
        WorkerRole::DiagnosticWorker,
        WorkerRole::ContentWorker,
        WorkerRole::IntegrationDoubleWorker,
        WorkerRole::CriticWorker,
        WorkerRole::AndroidPlatformWorker,
        WorkerRole::BackendAndServiceEngineeringWorker,
    ];

    /// The canonical registry name of this role.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PrimaryOrchestrator => "Primary Orchestrator",
            Self::RepositoryScout => "Repository Scout",
            Self::RequirementsPlanner => "Requirements Planner",
            Self::ArchitectureWorker => "Architecture Worker",
            Self::UiWorker => "UI Worker",
            Self::AndroidDataAndIntegrationWorker => "Android Data and Integration Worker",
            Self::TestAndQaWorker => "Test and QA Worker",
            Self::DebuggingWorker => "Debugging Worker",
            Self::SecurityWorker => "Security Worker",
            Self::VisualQaWorker => "Visual QA Worker",
            Self::PerformanceWorker => "Performance Worker",
            Self::DocumentationWorker => "Documentation Worker",
            Self::ReleaseWorker => "Release Worker",
            Self::ReconciliationWorker => "Reconciliation Worker",
            Self::EmulatorDriverWorker => "Emulator Driver Worker",
            Self::DiagnosticWorker => "Diagnostic Worker",
            Self::ContentWorker => "Content Worker",
            Self::IntegrationDoubleWorker => "Integration Double Worker",
            Self::CriticWorker => "Critic Worker",
            Self::AndroidPlatformWorker => "Android Platform Worker",
            Self::BackendAndServiceEngineeringWorker => "Backend & Service Engineering Worker",
        }
    }

    /// Resolve a canonical role name. Unknown names are rejected.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|role| role.as_str() == value.trim())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_thirty_canonical_kinds() {
        assert_eq!(COMMAND_REGISTRY.len(), 35);
        let mut kinds: Vec<_> = COMMAND_REGISTRY.iter().map(|s| s.kind).collect();
        kinds.sort_unstable();
        kinds.dedup();
        assert_eq!(kinds.len(), 35, "command kinds must be unique");
    }

    #[test]
    fn every_command_carries_all_fourteen_canonical_registry_fields() {
        // BS §76.1: every command is registered with all fourteen fields.
        for spec in command_registry() {
            assert!(!spec.kind.is_empty(), "commandKind");
            assert!(!spec.request_schema_ref.is_empty(), "requestSchemaRef");
            assert!(!spec.response_schema_ref.is_empty(), "responseSchemaRef");
            assert!(!spec.required_authority.is_empty(), "requiredAuthority");
            assert!(
                spec.required_capability.starts_with("CAP."),
                "requiredCapability"
            );
            assert!(!spec.project_scope.is_empty(), "projectScope");
            assert!(!spec.idempotency_policy.is_empty(), "idempotencyPolicy");
            assert!(!spec.timeout_policy.is_empty(), "timeoutPolicy");
            assert!(!spec.cancellation_policy.is_empty(), "cancellationPolicy");
            assert!(!spec.emitted_event_types.is_empty(), "emittedEventTypes");
            assert!(!spec.projection_effects.is_empty(), "projectionEffects");
            assert!(!spec.error_codes.is_empty(), "errorCodes");
        }
    }

    #[test]
    fn decision_resolve_and_local_or_device_are_registered() {
        let decision =
            resolve_command_kind("decision.resolve").expect("decision.resolve is registered");
        assert_eq!(decision.domain, TransactionDomain::Local);
        assert!(
            decision.sensitive_fields.contains(&"policyContextRef"),
            "decision.resolve declares its sensitive fields"
        );
        let validation =
            resolve_command_kind("validation.run").expect("validation.run is registered");
        assert_eq!(validation.domain, TransactionDomain::LocalOrDevice);
    }

    #[test]
    fn lifecycle_aliases_resolve_without_new_entries() {
        for alias in ["PauseTask", "CancelTask", "ResumeTask", "SubmitInstruction"] {
            let resolved = resolve_command_kind(alias).expect("alias resolves");
            assert!(COMMAND_REGISTRY.iter().any(|s| s.kind == resolved.kind));
        }
        assert!(resolve_command_kind("adb.install").is_none());
        assert!(resolve_command_kind("gradle.build").is_none());
    }

    #[test]
    fn command_registry_mirrors_the_canonical_registry() {
        let registry = command_registry();
        assert_eq!(registry, COMMAND_REGISTRY.as_slice());
        assert_eq!(registry.len(), 35);
        for spec in registry {
            assert_eq!(
                resolve_command_kind(spec.kind).map(|resolved| resolved.kind),
                Some(spec.kind),
                "every canonical kind must resolve to itself"
            );
        }
    }

    #[test]
    fn no_registered_kind_uses_a_forbidden_namespace() {
        // BS §76.1: "No command kind is registered in an `adb.`, `gradle.`,
        // `metro.`, `expo.`, or `emulator.` namespace".
        for spec in command_registry() {
            let namespace = spec.kind.split('.').next().expect("a namespace");
            assert!(
                !matches!(namespace, "adb" | "gradle" | "metro" | "expo" | "emulator"),
                "{} is in a forbidden namespace",
                spec.kind
            );
        }
    }

    fn envelope(schema_version: u32) -> UICommandEnvelope {
        UICommandEnvelope {
            schema_version,
            installation_id: "install".into(),
            user_scope: "user".into(),
            project_scope: "project".into(),
            command_kind: "task.start".into(),
            payload: serde_json::json!({ "goal": "build a notes app" }),
            expected_projection_revision: 7,
            idempotency_key: Some("key-1".into()),
            correlation_id: "corr-1".into(),
            causation_id: None,
            sensitive_field_policy: "default".into(),
        }
    }

    #[test]
    fn schema_version_mismatch_is_rejected_without_negotiation() {
        assert_eq!(envelope(SCHEMA_VERSION).check_schema_version(), Ok(()));
        let rejected = envelope(SCHEMA_VERSION + 1).check_schema_version();
        assert_eq!(rejected, Err(UIErrorCode::SchemaMismatch));
        assert_eq!(
            UIErrorCode::SchemaMismatch.category(),
            UIErrorCategory::Validation
        );
    }

    #[test]
    fn envelope_round_trips_as_camel_case_json() {
        let envelope = UICommandEnvelope {
            schema_version: SCHEMA_VERSION,
            installation_id: "install".into(),
            user_scope: "user".into(),
            project_scope: "project".into(),
            command_kind: "task.start".into(),
            payload: serde_json::json!({ "goal": "build a notes app" }),
            expected_projection_revision: 7,
            idempotency_key: Some("key-1".into()),
            correlation_id: "corr-1".into(),
            causation_id: None,
            sensitive_field_policy: "default".into(),
        };
        let json = serde_json::to_string(&envelope).expect("serializes");
        assert!(json.contains("\"schemaVersion\":1"));
        assert!(json.contains("\"commandKind\":\"task.start\""));
        let back: UICommandEnvelope = serde_json::from_str(&json).expect("deserializes");
        assert_eq!(back, envelope);
    }

    fn json_keys(value: &serde_json::Value) -> Vec<String> {
        let mut keys: Vec<String> = value
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect();
        keys.sort_unstable();
        keys
    }

    #[test]
    fn response_envelope_matches_the_canonical_field_list() {
        let envelope = UIResponseEnvelope {
            response_id: "response-1".into(),
            command_id: "command-1".into(),
            correlation_id: "corr-1".into(),
            causation_id: None,
            project_id: "project".into(),
            task_id_optional: Some("task-1".into()),
            status: UIResponseStatus::Completed,
            result_schema_ref_optional: None,
            result_ref_optional: Some(serde_json::json!({ "task": "ok" })),
            projection_snapshot_ref_optional: Some("projection:project:4".into()),
            event_range_optional: Some(EventRange {
                from_sequence: 3,
                to_sequence: 4,
            }),
            authority_decision_ref: "decision:task.start:corr-1".into(),
            diagnostic_ref_optional: None,
            created_at: "2026-01-01T00:00:00Z".into(),
        };
        let value = serde_json::to_value(&envelope).expect("serializes");
        let mut expected = [
            "responseId",
            "commandId",
            "correlationId",
            "causationId",
            "projectId",
            "taskIdOptional",
            "status",
            "resultSchemaRefOptional",
            "resultRefOptional",
            "projectionSnapshotRefOptional",
            "eventRangeOptional",
            "authorityDecisionRef",
            "diagnosticRefOptional",
            "createdAt",
        ];
        expected.sort_unstable();
        assert_eq!(json_keys(&value), expected);
        assert_eq!(value["status"], "COMPLETED");
        let back: UIResponseEnvelope = serde_json::from_value(value).expect("deserializes");
        assert_eq!(back, envelope);
    }

    #[test]
    fn error_envelope_matches_the_canonical_field_list() {
        let envelope = UIErrorEnvelope {
            error_id: "error-1".into(),
            command_id: "command-1".into(),
            correlation_id: "corr-1".into(),
            causation_id: None,
            code: UIErrorCode::StaleProjection,
            category: UIErrorCode::StaleProjection.category(),
            safe_message: "the projection moved".into(),
            retryable: true,
            retry_after_optional: None,
            recovery_action_optional: Some("reopen the project".into()),
            diagnostic_ref: String::new(),
            authority_decision_ref: "decision:task.start:corr-1".into(),
            sensitive_data_omitted: true,
            created_at: "2026-01-01T00:00:00Z".into(),
        };
        let value = serde_json::to_value(&envelope).expect("serializes");
        let mut expected = [
            "errorId",
            "commandId",
            "correlationId",
            "causationId",
            "code",
            "category",
            "safeMessage",
            "retryable",
            "retryAfterOptional",
            "recoveryActionOptional",
            "diagnosticRef",
            "authorityDecisionRef",
            "sensitiveDataOmitted",
            "createdAt",
        ];
        expected.sort_unstable();
        assert_eq!(json_keys(&value), expected);
        assert_eq!(value["category"], "STALE_PROJECTION");
        let back: UIErrorEnvelope = serde_json::from_value(value).expect("deserializes");
        assert_eq!(back, envelope);
    }

    #[test]
    fn event_subscription_matches_the_canonical_field_list() {
        let subscription = EventSubscription {
            subscription_id: "subscription-1".into(),
            connection_id: "connection-1".into(),
            project_id: "project".into(),
            task_id_optional: None,
            from_event_sequence: 12,
            snapshot_revision_optional: Some(12),
            requested_projection_kinds: vec!["task".into(), "preview".into()],
            acknowledged_event_sequence: 11,
            heartbeat_interval: 5_000,
            max_batch_size: 64,
            backpressure_policy: "pause_and_replay".into(),
            status: EventSubscriptionStatus::Active,
        };
        let value = serde_json::to_value(&subscription).expect("serializes");
        let mut expected = [
            "subscriptionId",
            "connectionId",
            "projectId",
            "taskIdOptional",
            "fromEventSequence",
            "snapshotRevisionOptional",
            "requestedProjectionKinds",
            "acknowledgedEventSequence",
            "heartbeatInterval",
            "maxBatchSize",
            "backpressurePolicy",
            "status",
        ];
        expected.sort_unstable();
        assert_eq!(json_keys(&value), expected);
        assert_eq!(value["status"], "ACTIVE");
        let back: EventSubscription = serde_json::from_value(value).expect("deserializes");
        assert_eq!(back, subscription);
    }

    #[test]
    fn command_kind_is_checked_against_the_registry() {
        let envelope = envelope(SCHEMA_VERSION);
        assert_eq!(
            envelope.check_command_kind().map(|spec| spec.kind),
            Ok("task.start")
        );

        let mut unknown = envelope;
        unknown.command_kind = "adb.install".into();
        assert_eq!(
            unknown.check_command_kind(),
            Err(UIErrorCode::UnknownCommand)
        );

        // A lifecycle UI alias resolves to its canonical entry.
        let mut alias = unknown;
        alias.command_kind = "PauseTask".into();
        assert_eq!(
            alias.check_command_kind().map(|spec| spec.kind),
            Ok("task.pause")
        );
    }

    #[test]
    fn acknowledgement_advances_monotonically_and_duplicates_are_harmless() {
        let mut subscription = EventSubscription {
            subscription_id: "subscription-1".into(),
            connection_id: "connection-1".into(),
            project_id: "project".into(),
            task_id_optional: None,
            from_event_sequence: 12,
            snapshot_revision_optional: Some(12),
            requested_projection_kinds: vec!["task".into()],
            acknowledged_event_sequence: 11,
            heartbeat_interval: 5_000,
            max_batch_size: 64,
            backpressure_policy: "pause_and_replay".into(),
            status: EventSubscriptionStatus::Active,
        };
        assert!(subscription.acknowledge(12));
        assert!(!subscription.acknowledge(12), "a duplicate is harmless");
        assert!(!subscription.acknowledge(9), "the cursor never regresses");
        assert_eq!(subscription.acknowledged_event_sequence, 12);
        assert!(subscription.acknowledge(20));
        assert_eq!(subscription.acknowledged_event_sequence, 20);
    }

    #[test]
    fn a_sequence_beyond_the_next_contiguous_one_is_a_gap() {
        let mut subscription = EventSubscription {
            subscription_id: "subscription-1".into(),
            connection_id: "connection-1".into(),
            project_id: "project".into(),
            task_id_optional: None,
            from_event_sequence: 12,
            snapshot_revision_optional: Some(12),
            requested_projection_kinds: vec!["task".into()],
            acknowledged_event_sequence: 12,
            heartbeat_interval: 5_000,
            max_batch_size: 64,
            backpressure_policy: "pause_and_replay".into(),
            status: EventSubscriptionStatus::Active,
        };
        assert!(!subscription.is_gap(13), "the next sequence is contiguous");
        assert!(!subscription.is_gap(12), "a replay is not a gap");
        assert!(subscription.is_gap(14), "a skipped sequence is a gap");
        assert!(subscription.is_gap(u64::MAX));
        // Saturation: the cursor at the maximum cannot wrap into a gap.
        subscription.acknowledged_event_sequence = u64::MAX;
        assert!(!subscription.is_gap(u64::MAX));
    }

    #[test]
    fn supervisor_connection_matches_the_canonical_field_list() {
        let connection = SupervisorConnection {
            connection_id: "connection-1".into(),
            ui_instance_id: "ui-1".into(),
            supervisor_instance_id: "supervisor-1".into(),
            protocol_version: SCHEMA_VERSION,
            installation_identity: "install-1".into(),
            authenticated_user_scope: "user-1".into(),
            project_scope: "project-1".into(),
            last_event_sequence: 7,
            heartbeat_state: "ACTIVE".into(),
            supervisor_health: "HEALTHY".into(),
            reconnect_policy: "RESUMABLE".into(),
        };
        let value = serde_json::to_value(&connection).expect("serializes");
        let mut expected = [
            "connection_id",
            "ui_instance_id",
            "supervisor_instance_id",
            "protocol_version",
            "installation_identity",
            "authenticated_user_scope",
            "project_scope",
            "last_event_sequence",
            "heartbeat_state",
            "supervisor_health",
            "reconnect_policy",
        ];
        expected.sort_unstable();
        assert_eq!(json_keys(&value), expected);
        let back: SupervisorConnection = serde_json::from_value(value).expect("deserializes");
        assert_eq!(back, connection);
    }

    #[test]
    fn supervisor_connection_refuses_a_version_mismatch_without_negotiation() {
        let connection = SupervisorConnection {
            connection_id: "connection-1".into(),
            ui_instance_id: "ui-1".into(),
            supervisor_instance_id: "supervisor-1".into(),
            protocol_version: SCHEMA_VERSION,
            installation_identity: "install-1".into(),
            authenticated_user_scope: "user-1".into(),
            project_scope: "project-1".into(),
            last_event_sequence: 7,
            heartbeat_state: "ACTIVE".into(),
            supervisor_health: "HEALTHY".into(),
            reconnect_policy: "RESUMABLE".into(),
        };
        assert_eq!(connection.check_protocol_version(SCHEMA_VERSION), Ok(()));
        assert_eq!(
            connection.check_protocol_version(SCHEMA_VERSION + 1),
            Err(UIErrorCode::SchemaMismatch)
        );
    }

    #[test]
    fn worker_role_registry_has_the_twenty_one_canonical_roles() {
        assert_eq!(WorkerRole::ALL.len(), 21);
        let mut names: Vec<_> = WorkerRole::ALL.iter().map(|role| role.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 21, "role names must be unique");
        for role in WorkerRole::ALL {
            assert_eq!(WorkerRole::parse(role.as_str()), Some(role));
        }
        // A legacy label is not a canonical role.
        assert_eq!(WorkerRole::parse("IMPLEMENTATION_WORKER"), None);
        assert_eq!(WorkerRole::parse(""), None);
    }
}

// Canonical schema records required by the command-payload coverage
// check (build spec §67.11). Field-list types only.

/// Canonical `ArtifactExportCommandPayload` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(missing_docs)]
pub struct ArtifactExportCommandPayload {
    pub artifact_id: String,
    pub artifact_kind: String,
    pub byte_count: u32,
    pub checkpoint_id: String,
    pub deployment_delivery: String,
    pub destination_file_identity: String,
    pub destination_hash: String,
    pub destination_kind: String,
    pub destination_path: String,
    pub evidence_id: String,
    pub export_id: String,
    pub export_operation_state: String,
    pub failure_evidence_id: String,
    pub idempotency_key: String,
    pub packaging_profile_id: String,
    pub policy_decision_id: String,
    pub post_copy_check: String,
    pub promotion_decision_id: String,
    pub reconciliation_reference: String,
    pub request_fingerprint: String,
    pub signing_identity_binding_id: String,
    pub source_artifact_hash: String,
    pub source_file_identity: String,
    pub source_path_reference: String,
    pub source_revision: String,
    pub validation_decision_id: String,
    pub verified_at: String,
}

/// Canonical `ArtifactExportResponsePayload` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[allow(missing_docs)]
pub struct ArtifactExportResponsePayload {
    pub artifact_id: String,
    pub artifact_kind: String,
    pub byte_count: u32,
    pub checkpoint_id: String,
    pub deployment_delivery: String,
    pub destination_file_identity: String,
    pub destination_hash: String,
    pub destination_kind: String,
    pub destination_path_reference: String,
    pub evidence_id: String,
    pub export_id: String,
    pub export_operation_state: String,
    pub failure_evidence_id: String,
    pub idempotency_key: String,
    pub packaging_profile_id: String,
    pub policy_decision_id: String,
    pub post_copy_check: String,
    pub promotion_decision_id: String,
    pub reconciliation_reference: String,
    pub request_fingerprint: String,
    pub signing_identity_binding_id: String,
    pub source_artifact_hash: String,
    pub source_file_identity: String,
    pub source_path_reference: String,
    pub source_revision: String,
    pub validation_decision_id: String,
    pub verified_at: String,
}
