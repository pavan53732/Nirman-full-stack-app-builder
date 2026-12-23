//! `nirman-artifacts` — `ArtifactAuthority`, `PackagingProfile` admission, and
//! the local export handler (TA §57.1, §83).
//!
//! The export lifecycle is the exact transition table of build spec §78.2,
//! and the durable record is the canonical `ExportVerificationRecord`
//! (nirman-schemas.md §2.74) from `nirman-domain`. This crate fills that
//! record; it defines no second export record type.
//!
//! A copy that may have partially completed enters `UNKNOWN` and is never
//! retried until reconciliation has inspected the destination and compared
//! identity and hashes. Source access (`SOURCE_ACCESS_ONLY`) is classified
//! and recorded, but it never satisfies deployment delivery.

mod delivery;
mod error;
mod handler;
mod hash;
mod inspect;
mod profile;
mod promotion;
mod record;
mod signing;
mod state;

pub use delivery::{
    ArtifactRecord, ArtifactSet, DeliveryAdmission, DeliveryRefusal, DeliveryState, admit_delivery,
};
pub use error::ExportError;
pub use handler::{
    ArtifactCopier, CopyOutcome, CopyingRecovery, FsCopier, LocalArtifactExporter,
    approve_local_destination,
};
pub use hash::{content_hash, content_hash_file};
pub use inspect::{
    AndroidArtifactInspectionRecord, AndroidArtifactInspector, InspectionOutcome,
    InspectionRequest, InspectionResult, InspectionVerdict, SignatureSchemePresence,
};
pub use profile::{
    ArtifactKind, DeploymentDelivery, DestinationKind, PackagingAdmission, admit_packaging_profile,
};
pub use promotion::{
    ArtifactPromotion, PromotedArtifact, PromotionRefusal, admit_artifact_promotion,
};
pub use record::{
    ExportOutcome, ExportRequest, apk_export_view, file_identity, format_rfc3339, now_rfc3339,
    record_state, validate_reconciliation_evidence, validate_verified_record,
};
pub use signing::{
    CertificateInspection, CertificateInspectionResult, SigningIdentityBinding, SigningOperation,
    SigningOperationState, SigningState, SigningVerificationError, VerifiedSigningIdentity,
    verify_signing_identity,
};
pub use state::ExportState;
