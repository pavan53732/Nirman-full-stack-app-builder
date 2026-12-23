//! Typed errors of the export handler and the packaging-profile admission.

use std::fmt;

use crate::inspect::InspectionResult;
use crate::profile::ArtifactKind;
use crate::state::ExportState;

/// A typed failure of export admission, the copy lifecycle, or reconciliation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// Build spec §78.2 does not permit this state edge.
    IllegalTransition {
        /// The state the record is in.
        from: ExportState,
        /// The state that was requested.
        to: ExportState,
    },
    /// A durable record carries a state token outside the canonical set.
    InvalidStateToken {
        /// The unrecognized token.
        token: String,
    },
    /// The same idempotency key was reused with different request material.
    IdempotencyConflict {
        /// The reused key.
        idempotency_key: String,
    },
    /// An export id was reused by a different request.
    DuplicateExportId {
        /// The reused export id.
        export_id: String,
    },
    /// The packaging profile is malformed or declares no usable artifact.
    UnknownPackagingProfile {
        /// The profile identity.
        profile_id: String,
        /// Why the profile was rejected.
        reason: &'static str,
    },
    /// The profile does not declare the requested artifact kind.
    ArtifactKindNotDeclared {
        /// The profile identity.
        profile_id: String,
        /// The requested kind.
        artifact_kind: ArtifactKind,
    },
    /// A deployment destination is not the local Windows filesystem.
    ExternalDestinationRejected {
        /// The rejected destination.
        destination: String,
    },
    /// The destination is outside the approved destination root.
    DestinationOutsideApprovedScope {
        /// The rejected destination.
        destination: String,
        /// The approved root.
        approved_root: String,
    },
    /// The destination root, or the destination's parent, is unavailable.
    DestinationUnavailable {
        /// The path that could not be resolved.
        destination: String,
    },
    /// Source access cannot satisfy deployment delivery (BS §78.3).
    SourceAccessIsNotDeployment,
    /// The destination still holds an attempt that was never reconciled.
    UnresolvedPriorAttempt {
        /// The destination.
        destination: String,
        /// The unresolved export.
        prior_export_id: String,
    },
    /// The source artifact is missing or not a regular file.
    SourceUnavailable {
        /// The source path.
        source: String,
    },
    /// The declared verified-artifact hash does not match the source bytes.
    UnverifiedSourceArtifact {
        /// The declared hash.
        declared: String,
        /// The observed hash.
        observed: String,
    },
    /// A required admission identity or decision reference is empty.
    MissingAdmissionField {
        /// The canonical field name.
        field: &'static str,
    },
    /// The artifact is larger than the canonical `byteCount` field can carry.
    ByteCountOverflow {
        /// The observed size.
        byte_count: u64,
    },
    /// Reconciliation was requested for a record that is not `UNKNOWN`.
    NotReconcilable {
        /// The export id.
        export_id: String,
        /// Its current state.
        state: ExportState,
    },
    /// No durable record exists for the export id.
    ExportNotFound {
        /// The export id.
        export_id: String,
    },
    /// Only APK and AAB artifacts are inspectable; source access is not.
    ArtifactKindNotInspectable {
        /// The requested kind.
        artifact_kind: ArtifactKind,
    },
    /// Deployment export requires an `AndroidArtifactInspectionRecord`
    /// (build spec §78.1) and the request carried none.
    MissingArtifactInspection,
    /// The supplied inspection did not return `PASS`.
    ArtifactInspectionNotAdmissible {
        /// The inspected artifact.
        artifact_id: String,
        /// The inspection result.
        result: InspectionResult,
    },
    /// The supplied inspection is bound to different artifact material.
    ArtifactInspectionMismatch {
        /// The canonical field name.
        field: &'static str,
        /// What the export request declares.
        expected: String,
        /// What the inspection record carries.
        observed: String,
    },
    /// A durable record does not match the request that claims it.
    RecordRequestMismatch {
        /// The canonical field name.
        field: &'static str,
        /// What the request carries.
        expected: String,
        /// What the record carries.
        observed: String,
    },
    /// A durable record is not in the state the operation requires.
    RecordStateMismatch {
        /// The required state.
        expected: ExportState,
        /// The record's state.
        observed: ExportState,
    },
    /// A `VERIFIED` record is missing a field its state requires.
    IncompleteVerifiedRecord {
        /// The canonical field name.
        field: &'static str,
    },
    /// A record is not the `APKExportRecord` view (TA §74.3).
    NotAnApkExportView {
        /// The canonical field name.
        field: &'static str,
        /// The record's value.
        observed: String,
    },
    /// An `UNKNOWN` or `RECONCILING` record lacks mandatory reconciliation
    /// evidence (TA §83.2).
    MissingReconciliationEvidence {
        /// The canonical field name.
        field: &'static str,
    },
    /// A durable `COPYING` record was not resolved by inspection and cannot be
    /// advanced by build spec §78.2.
    NotRecoverable {
        /// The export id.
        export_id: String,
        /// Its current state.
        state: ExportState,
    },
}

impl fmt::Display for ExportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IllegalTransition { from, to } => {
                write!(formatter, "illegal export transition {from} -> {to}")
            }
            Self::InvalidStateToken { token } => {
                write!(formatter, "invalid export state token {token:?}")
            }
            Self::IdempotencyConflict { idempotency_key } => write!(
                formatter,
                "idempotency key {idempotency_key:?} was reused with a different request fingerprint"
            ),
            Self::DuplicateExportId { export_id } => {
                write!(formatter, "export id {export_id:?} is already recorded")
            }
            Self::UnknownPackagingProfile { profile_id, reason } => {
                write!(
                    formatter,
                    "packaging profile {profile_id:?} rejected: {reason}"
                )
            }
            Self::ArtifactKindNotDeclared {
                profile_id,
                artifact_kind,
            } => write!(
                formatter,
                "packaging profile {profile_id:?} does not declare {}",
                artifact_kind.as_str()
            ),
            Self::ExternalDestinationRejected { destination } => write!(
                formatter,
                "destination {destination:?} is not the local Windows filesystem"
            ),
            Self::DestinationOutsideApprovedScope {
                destination,
                approved_root,
            } => write!(
                formatter,
                "destination {destination:?} is outside the approved root {approved_root:?}"
            ),
            Self::DestinationUnavailable { destination } => {
                write!(formatter, "destination {destination:?} cannot be resolved")
            }
            Self::SourceAccessIsNotDeployment => {
                formatter.write_str("SOURCE_ACCESS_ONLY never satisfies deployment delivery")
            }
            Self::UnresolvedPriorAttempt {
                destination,
                prior_export_id,
            } => write!(
                formatter,
                "destination {destination:?} holds unreconciled export {prior_export_id:?}"
            ),
            Self::SourceUnavailable { source } => {
                write!(formatter, "source artifact {source:?} is unavailable")
            }
            Self::UnverifiedSourceArtifact { declared, observed } => write!(
                formatter,
                "source artifact is not the verified artifact: declared {declared:?}, observed {observed:?}"
            ),
            Self::MissingAdmissionField { field } => {
                write!(formatter, "admission field {field} is empty")
            }
            Self::ByteCountOverflow { byte_count } => write!(
                formatter,
                "artifact size {byte_count} exceeds the canonical byteCount field"
            ),
            Self::NotReconcilable { export_id, state } => write!(
                formatter,
                "export {export_id:?} in state {state} cannot be reconciled"
            ),
            Self::ExportNotFound { export_id } => {
                write!(formatter, "export {export_id:?} is not recorded")
            }
            Self::ArtifactKindNotInspectable { artifact_kind } => write!(
                formatter,
                "{} is not an inspectable artifact kind; only APK and AAB are inspected",
                artifact_kind.as_str()
            ),
            Self::MissingArtifactInspection => formatter.write_str(
                "deployment export requires an AndroidArtifactInspectionRecord (build spec §78.1)",
            ),
            Self::ArtifactInspectionNotAdmissible {
                artifact_id,
                result,
            } => write!(
                formatter,
                "artifact inspection of {artifact_id:?} is {} and does not admit export",
                result.as_str()
            ),
            Self::ArtifactInspectionMismatch {
                field,
                expected,
                observed,
            } => write!(
                formatter,
                "artifact inspection is bound to different material: {field} expected {expected:?}, inspection has {observed:?}"
            ),
            Self::RecordRequestMismatch {
                field,
                expected,
                observed,
            } => write!(
                formatter,
                "durable record does not match its request: {field} expected {expected:?}, record has {observed:?}"
            ),
            Self::RecordStateMismatch { expected, observed } => write!(
                formatter,
                "durable record is {observed}, but the operation requires {expected}"
            ),
            Self::IncompleteVerifiedRecord { field } => write!(
                formatter,
                "a VERIFIED export record requires {field}, but it is empty"
            ),
            Self::NotAnApkExportView { field, observed } => write!(
                formatter,
                "record is not the APKExportRecord view: {field} is {observed:?}"
            ),
            Self::MissingReconciliationEvidence { field } => write!(
                formatter,
                "an UNKNOWN or RECONCILING export record requires {field}, but it is empty"
            ),
            Self::NotRecoverable { export_id, state } => write!(
                formatter,
                "export {export_id:?} in state {state} has no restart recovery to resolve"
            ),
        }
    }
}

impl std::error::Error for ExportError {}
