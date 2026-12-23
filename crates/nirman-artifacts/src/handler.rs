//! The local artifact export handler (build spec §78.2, technical
//! architecture §83).
//!
//! One `ExportVerificationRecord` is created before copying and advanced only
//! along the exact transitions of build spec §78.2. A copy whose outcome may
//! be partial enters `UNKNOWN`; it is never retried until reconciliation has
//! inspected the destination and compared identity and hashes.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use nirman_domain::ExportVerificationRecord;

use crate::delivery::{ArtifactSet, admit_delivery};
use crate::error::ExportError;
use crate::hash::content_hash_file;
use crate::inspect::InspectionResult;
use crate::profile::{DestinationKind, PackagingAdmission, admit_packaging_profile};
use crate::promotion::PromotedArtifact;
use crate::record::{
    ExportOutcome, ExportRequest, base_record, blocked_record, file_identity, now_rfc3339,
    record_state,
};
use crate::state::ExportState;

/// How a copy attempt ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyOutcome {
    /// The copy completed.
    Complete,
    /// The copy may have partially completed; the destination is unknown.
    Interrupted,
    /// The copy failed with no ambiguity about what was written.
    Failed,
}

/// The typed result of resolving a durable `COPYING` record.
///
/// Build spec §78.2 defines no transition out of `COPYING` on restart, so a
/// record left there by a supervisor crash is unresolved. This outcome says
/// what must be inspected; it never rewrites the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CopyingRecovery {
    /// The record is durable in `COPYING` and must be resolved by inspecting
    /// the destination before any retry.
    ReconcileRequired {
        /// The export id.
        export_id: String,
        /// The destination to inspect.
        destination_path_reference: String,
        /// The hash the copied bytes would have.
        source_artifact_hash: String,
        /// The expected byte count.
        byte_count: u32,
        /// What an authority must do before any retry.
        guidance: String,
    },
}

/// The copy primitive the handler uses.
///
/// It exists so a test can produce an interrupted or corrupted copy that the
/// real filesystem would not reliably reproduce.
pub trait ArtifactCopier {
    /// Copy `source` to `destination`.
    fn copy(&mut self, source: &Path, destination: &Path) -> CopyOutcome;
}

/// The real filesystem copier.
#[derive(Debug, Default, Clone, Copy)]
pub struct FsCopier;

impl ArtifactCopier for FsCopier {
    fn copy(&mut self, source: &Path, destination: &Path) -> CopyOutcome {
        match fs::copy(source, destination) {
            Ok(_) => CopyOutcome::Complete,
            // A failed copy that left a destination file may have written a
            // prefix: the outcome is unknown, never a definite failure.
            Err(_) if destination.exists() => CopyOutcome::Interrupted,
            Err(_) => CopyOutcome::Failed,
        }
    }
}

/// Validate an approved local deployment destination.
///
/// The destination must be an absolute path on the local filesystem, not a
/// URI or UNC share, and its existing parent must resolve inside
/// `approved_root`.
///
/// # Errors
///
/// Returns [`ExportError::ExternalDestinationRejected`],
/// [`ExportError::DestinationOutsideApprovedScope`], or
/// [`ExportError::DestinationUnavailable`].
pub fn approve_local_destination(
    approved_root: &Path,
    destination: &Path,
) -> Result<PathBuf, ExportError> {
    let display = destination.display().to_string();
    if !destination.is_absolute() {
        return Err(ExportError::ExternalDestinationRejected {
            destination: display,
        });
    }
    let text = destination.to_string_lossy();
    if text.contains("://") || text.starts_with("\\\\") || text.starts_with("//") {
        return Err(ExportError::ExternalDestinationRejected {
            destination: display,
        });
    }
    let Some(file_name) = destination.file_name() else {
        return Err(ExportError::DestinationUnavailable {
            destination: display,
        });
    };
    let Some(parent) = destination.parent() else {
        return Err(ExportError::DestinationUnavailable {
            destination: display,
        });
    };
    let root =
        fs::canonicalize(approved_root).map_err(|_| ExportError::DestinationUnavailable {
            destination: approved_root.display().to_string(),
        })?;
    let parent = fs::canonicalize(parent).map_err(|_| ExportError::DestinationUnavailable {
        destination: display.clone(),
    })?;
    if !parent.starts_with(&root) {
        return Err(ExportError::DestinationOutsideApprovedScope {
            destination: display,
            approved_root: root.display().to_string(),
        });
    }
    let resolved = parent.join(file_name);
    // Resolving only the parent is not enough: an existing destination can
    // itself be a symlink or reparse point, and `fs::copy` writes through it
    // to whatever it targets. Resolve the destination too, so a link that
    // escapes the approved root is rejected instead of followed.
    match fs::symlink_metadata(&resolved) {
        Ok(_) => {
            let existing =
                fs::canonicalize(&resolved).map_err(|_| ExportError::DestinationUnavailable {
                    destination: resolved.display().to_string(),
                })?;
            if !existing.starts_with(&root) {
                return Err(ExportError::DestinationOutsideApprovedScope {
                    destination: display,
                    approved_root: root.display().to_string(),
                });
            }
            if existing.is_dir() {
                return Err(ExportError::DestinationUnavailable {
                    destination: existing.display().to_string(),
                });
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => {
            return Err(ExportError::DestinationUnavailable {
                destination: display,
            });
        }
    }
    Ok(resolved)
}

/// Whether `destination` still resolves inside `approved_root`.
///
/// The destination's parent must exist and resolve inside the root. An
/// existing destination must itself resolve inside the root, so a link or
/// reparse point that leaves it is refused. A destination that does not exist
/// yet is in scope; its absence is resolved by the caller.
fn destination_stays_approved(approved_root: &Path, destination: &Path) -> bool {
    let Ok(root) = fs::canonicalize(approved_root) else {
        return false;
    };
    let Some(parent) = destination.parent() else {
        return false;
    };
    let Ok(parent) = fs::canonicalize(parent) else {
        return false;
    };
    if !parent.starts_with(&root) {
        return false;
    }
    match fs::symlink_metadata(destination) {
        Ok(_) => fs::canonicalize(destination).is_ok_and(|resolved| resolved.starts_with(&root)),
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

/// The local artifact export handler.
///
/// It owns the durable records and the idempotency index in memory; a hosted
/// control plane persists them through its storage authority.
pub struct LocalArtifactExporter {
    approved_root: PathBuf,
    copier: Box<dyn ArtifactCopier>,
    records: BTreeMap<String, ExportVerificationRecord>,
    /// idempotency key -> (request fingerprint, export id)
    idempotency: BTreeMap<String, (String, String)>,
}

impl LocalArtifactExporter {
    /// A handler that copies with the real filesystem.
    #[must_use]
    pub fn new(approved_root: impl Into<PathBuf>) -> Self {
        Self::with_copier(approved_root, Box::new(FsCopier))
    }

    /// A handler with an injected copy primitive.
    #[must_use]
    pub fn with_copier(approved_root: impl Into<PathBuf>, copier: Box<dyn ArtifactCopier>) -> Self {
        Self {
            approved_root: approved_root.into(),
            copier,
            records: BTreeMap::new(),
            idempotency: BTreeMap::new(),
        }
    }

    /// The approved destination root.
    #[must_use]
    pub fn approved_root(&self) -> &Path {
        &self.approved_root
    }

    /// The current durable record for an export id, if any.
    #[must_use]
    pub fn record(&self, export_id: &str) -> Option<&ExportVerificationRecord> {
        self.records.get(export_id)
    }

    /// Export a verified artifact, or record why admission refused it.
    ///
    /// Admission failures produce a durable `BLOCKED` record and return
    /// `Ok`; a malformed profile, a duplicate export id, or a conflicting
    /// idempotency key returns a typed error.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError::UnknownPackagingProfile`],
    /// [`ExportError::IdempotencyConflict`], or
    /// [`ExportError::DuplicateExportId`].
    pub fn export(&mut self, request: &ExportRequest) -> Result<ExportOutcome, ExportError> {
        let fingerprint = request.fingerprint();

        if let Some((prior_fingerprint, prior_export_id)) =
            self.idempotency.get(&request.idempotency_key)
        {
            if prior_fingerprint != &fingerprint {
                return Err(ExportError::IdempotencyConflict {
                    idempotency_key: request.idempotency_key.clone(),
                });
            }
            let record = self.records.get(prior_export_id).cloned().ok_or_else(|| {
                ExportError::ExportNotFound {
                    export_id: prior_export_id.clone(),
                }
            })?;
            return Ok(ExportOutcome {
                record,
                replayed: true,
            });
        }
        if self.records.contains_key(&request.export_id) {
            return Err(ExportError::DuplicateExportId {
                export_id: request.export_id.clone(),
            });
        }

        let admission = admit_packaging_profile(&request.packaging_profile)?;
        let raw_destination = request.destination_path.display().to_string();

        if !admission
            .deployment_delivery(request.artifact_kind)
            .is_deployment()
        {
            return self.blocked(
                request,
                Some(&admission),
                &fingerprint,
                &raw_destination,
                "SOURCE_ACCESS_ONLY is not deployment delivery",
            );
        }
        if let Err(error) = admission.admits(request.artifact_kind) {
            return self.blocked(
                request,
                Some(&admission),
                &fingerprint,
                &raw_destination,
                &error.to_string(),
            );
        }
        if request.destination_kind != DestinationKind::LocalWindowsFilesystem {
            return self.blocked(
                request,
                Some(&admission),
                &fingerprint,
                &raw_destination,
                "external deployment destination rejected",
            );
        }

        let destination =
            match approve_local_destination(&self.approved_root, &request.destination_path) {
                Ok(destination) => destination,
                Err(error) => {
                    return self.blocked(
                        request,
                        Some(&admission),
                        &fingerprint,
                        &raw_destination,
                        &error.to_string(),
                    );
                }
            };
        let destination_reference = destination.display().to_string();

        // A durable COPYING record is a prior attempt whose copy outcome was
        // never observed (the supervisor died between the durable COPYING
        // write and the outcome write). Build spec §78.2 gives it no restart
        // edge, so it is unresolved exactly like UNKNOWN and RECONCILING: it
        // must be inspected before the destination is written again.
        if let Some(prior) = self.records.values().find(|record| {
            record.destination_path_reference == destination_reference
                && matches!(
                    ExportState::parse(&record.export_operation_state),
                    Some(ExportState::Unknown | ExportState::Reconciling | ExportState::Copying)
                )
        }) {
            let error = ExportError::UnresolvedPriorAttempt {
                destination: destination_reference.clone(),
                prior_export_id: prior.export_id.clone(),
            };
            return self.blocked(
                request,
                Some(&admission),
                &fingerprint,
                &destination_reference,
                &error.to_string(),
            );
        }

        let Some(source_metadata) = fs::metadata(&request.source_path)
            .ok()
            .filter(std::fs::Metadata::is_file)
        else {
            return self.blocked(
                request,
                Some(&admission),
                &fingerprint,
                &destination_reference,
                &ExportError::SourceUnavailable {
                    source: request.source_path.display().to_string(),
                }
                .to_string(),
            );
        };
        let source_len = source_metadata.len();
        let Ok(byte_count) = u32::try_from(source_len) else {
            return self.blocked(
                request,
                Some(&admission),
                &fingerprint,
                &destination_reference,
                &ExportError::ByteCountOverflow {
                    byte_count: source_len,
                }
                .to_string(),
            );
        };
        let Ok(source_hash) = content_hash_file(&request.source_path) else {
            return self.blocked(
                request,
                Some(&admission),
                &fingerprint,
                &destination_reference,
                &ExportError::SourceUnavailable {
                    source: request.source_path.display().to_string(),
                }
                .to_string(),
            );
        };
        if request.declared_source_hash != source_hash {
            return self.blocked(
                request,
                Some(&admission),
                &fingerprint,
                &destination_reference,
                &ExportError::UnverifiedSourceArtifact {
                    declared: request.declared_source_hash.clone(),
                    observed: source_hash,
                }
                .to_string(),
            );
        }
        for (field, value) in [
            ("sourceRevision", &request.source_revision),
            ("checkpointId", &request.checkpoint_id),
            ("policyDecisionId", &request.policy_decision_id),
            (
                "signingIdentityBindingId",
                &request.signing_identity_binding_id,
            ),
            ("validationDecisionId", &request.validation_decision_id),
            ("promotionDecisionId", &request.promotion_decision_id),
        ] {
            if value.trim().is_empty() {
                return self.blocked(
                    request,
                    Some(&admission),
                    &fingerprint,
                    &destination_reference,
                    &ExportError::MissingAdmissionField { field }.to_string(),
                );
            }
        }

        // Build spec §78.1: deployment export admission requires an
        // authoritative `AndroidArtifactInspectionRecord` that is `PASS` and
        // bound to this artifact, kind, and bytes. The record is evidence;
        // this handler only evaluates it.
        let Some(inspection) = request.inspection.as_ref() else {
            return self.blocked(
                request,
                Some(&admission),
                &fingerprint,
                &destination_reference,
                &ExportError::MissingArtifactInspection.to_string(),
            );
        };
        if inspection.result != InspectionResult::Pass {
            return self.blocked(
                request,
                Some(&admission),
                &fingerprint,
                &destination_reference,
                &ExportError::ArtifactInspectionNotAdmissible {
                    artifact_id: inspection.artifact_id.clone(),
                    result: inspection.result,
                }
                .to_string(),
            );
        }
        for (field, expected, observed) in [
            (
                "artifactId",
                request.artifact_id.as_str(),
                inspection.artifact_id.as_str(),
            ),
            (
                "artifactKind",
                request.artifact_kind.as_str(),
                inspection.artifact_kind.as_str(),
            ),
            (
                "artifactFingerprint",
                source_hash.as_str(),
                inspection.artifact_fingerprint.as_str(),
            ),
        ] {
            if expected != observed {
                return self.blocked(
                    request,
                    Some(&admission),
                    &fingerprint,
                    &destination_reference,
                    &ExportError::ArtifactInspectionMismatch {
                        field,
                        expected: expected.to_owned(),
                        observed: observed.to_owned(),
                    }
                    .to_string(),
                );
            }
        }

        let source_identity = file_identity(&request.source_path, source_len);
        let mut record = base_record(
            request,
            &admission,
            &fingerprint,
            &destination_reference,
            &source_hash,
            &source_identity,
            byte_count,
        );
        // The record exists durably before any byte is copied (TA §83.2).
        self.persist(record.clone());
        record = advance(record, ExportState::Copying)?;
        self.persist(record.clone());

        record = match self.copier.copy(&request.source_path, &destination) {
            CopyOutcome::Complete => self.verify_copied(record, &destination, source_len)?,
            CopyOutcome::Interrupted => into_unknown(
                record,
                "copy interrupted; destination inspection required before retry",
            )?,
            CopyOutcome::Failed => {
                let mut failed = advance(record, ExportState::Failed)?;
                failed.post_copy_check =
                    "copy failed with a definite error; nothing ambiguous was written".to_owned();
                failed.failure_evidence_id = format!("EV-EXPORT-{}-COPY", failed.export_id);
                failed
            }
        };

        self.persist(record.clone());
        Ok(ExportOutcome {
            record,
            replayed: false,
        })
    }

    /// Export a verified artifact only after delivery admission.
    ///
    /// This is the strict path: the artifact set must own a promoted artifact
    /// whose revision, packaging declarations, signing state, and delivery
    /// state agree with the request (BS §78.1; TA §83.1). A refusal is
    /// recorded as a durable `BLOCKED` export, exactly like the other
    /// admission refusals; it is never a silent success.
    ///
    /// # Errors
    ///
    /// Returns the same typed errors as [`Self::export`].
    pub fn export_admitted(
        &mut self,
        request: &ExportRequest,
        artifacts: &ArtifactSet,
        promotion: &PromotedArtifact,
    ) -> Result<ExportOutcome, ExportError> {
        let admission = admit_packaging_profile(&request.packaging_profile)?;
        let raw_destination = request.destination_path.display().to_string();
        if let Err(refusal) = admit_delivery(request, artifacts, &admission, promotion) {
            return self.blocked(
                request,
                Some(&admission),
                &request.fingerprint(),
                &raw_destination,
                &refusal.to_string(),
            );
        }
        self.export(request)
    }

    /// Resolve an `UNKNOWN` export by inspecting the destination.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError::ExportNotFound`],
    /// [`ExportError::NotReconcilable`], or an illegal-transition error.
    pub fn reconcile(&mut self, export_id: &str) -> Result<ExportOutcome, ExportError> {
        let record =
            self.records
                .get(export_id)
                .cloned()
                .ok_or_else(|| ExportError::ExportNotFound {
                    export_id: export_id.to_owned(),
                })?;
        let state = record_state(&record)?;
        if state != ExportState::Unknown {
            return Err(ExportError::NotReconcilable {
                export_id: export_id.to_owned(),
                state,
            });
        }

        let mut record = advance(record, ExportState::Reconciling)?;
        self.persist(record.clone());

        // The destination must still resolve inside the approved local root
        // before its bytes can resolve the outcome. Since the export was
        // recorded, the path may have been replaced by a link or reparse point
        // that leaves the root; verifying through it would certify delivery to
        // a location the user never approved. BS §78.2 admits
        // `RECONCILING -> BLOCKED` when the destination is no longer available
        // for inspection.
        let destination = PathBuf::from(&record.destination_path_reference);
        if !destination_stays_approved(&self.approved_root, &destination) {
            record.post_copy_check =
                "reconciliation cannot inspect the destination under the approved root".to_owned();
            record.failure_evidence_id = format!("EV-EXPORT-{}-RECONCILE", record.export_id);
            record = advance(record, ExportState::Blocked)?;
            self.persist(record.clone());
            return Ok(ExportOutcome {
                record,
                replayed: false,
            });
        }
        let next = match fs::metadata(&destination) {
            Ok(metadata) if metadata.is_file() => match content_hash_file(&destination) {
                Ok(destination_hash) => {
                    let destination_len = metadata.len();
                    // Compare against the identity recorded at export time,
                    // never against the current source file: the source may
                    // have been replaced since the copy, and its present
                    // length says nothing about what was copied.
                    let recorded_hash = record.source_artifact_hash.clone();
                    let recorded_len = u64::from(record.byte_count);
                    // A source that no longer hashes to the recorded value
                    // breaks the source/destination comparison BS §78.2
                    // requires for VERIFIED; the outcome cannot be resolved.
                    let source_changed =
                        content_hash_file(Path::new(&record.source_path_reference))
                            .is_ok_and(|current| current != recorded_hash);
                    record.destination_hash.clone_from(&destination_hash);
                    record.destination_file_identity = file_identity(&destination, destination_len);
                    if let Ok(bytes) = u32::try_from(destination_len) {
                        record.byte_count = bytes;
                    }
                    if destination_hash != recorded_hash || destination_len != recorded_len {
                        record.post_copy_check = format!(
                            "reconciled: destination mismatch (recorded source {recorded_hash}, {recorded_len} bytes; destination {destination_hash}, {destination_len} bytes)"
                        );
                        record.failure_evidence_id =
                            format!("EV-EXPORT-{}-RECONCILE", record.export_id);
                        ExportState::Failed
                    } else if source_changed {
                        record.post_copy_check = format!(
                            "reconciled: destination matches the recorded hash {recorded_hash}, but the source changed since the export; identity comparison cannot resolve the outcome"
                        );
                        record.failure_evidence_id =
                            format!("EV-EXPORT-{}-RECONCILE", record.export_id);
                        ExportState::Blocked
                    } else {
                        record.post_copy_check = format!(
                            "reconciled: destination matches source hash {destination_hash} and {destination_len} bytes"
                        );
                        record.verified_at = now_rfc3339();
                        record.evidence_id = format!("EV-EXPORT-{}", record.export_id);
                        ExportState::Verified
                    }
                }
                Err(_) => {
                    record.post_copy_check =
                        "reconciliation could not read the destination".to_owned();
                    ExportState::Blocked
                }
            },
            Ok(_) => {
                record.post_copy_check =
                    "reconciliation found a destination that is not a regular file".to_owned();
                ExportState::Blocked
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                record.post_copy_check =
                    "reconciliation found no destination file: the interrupted copy wrote nothing"
                        .to_owned();
                record.failure_evidence_id = format!("EV-EXPORT-{}-RECONCILE", record.export_id);
                ExportState::Failed
            }
            Err(_) => {
                record.post_copy_check =
                    "reconciliation could not inspect the destination".to_owned();
                ExportState::Blocked
            }
        };

        record = advance(record, next)?;
        self.persist(record.clone());
        Ok(ExportOutcome {
            record,
            replayed: false,
        })
    }

    /// Resolve a durable record left in `COPYING` by a supervisor crash.
    ///
    /// Build spec §78.2 gives `COPYING` no restart edge, so the record is
    /// never overwritten, advanced, or retried from here. The call reports
    /// [`CopyingRecovery::ReconcileRequired`] with inspection-based guidance
    /// instead of inventing a transition.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError::ExportNotFound`] for an unknown export id and
    /// [`ExportError::NotRecoverable`] when the record is not `COPYING`.
    pub fn recover_copying(&self, export_id: &str) -> Result<CopyingRecovery, ExportError> {
        let record = self
            .records
            .get(export_id)
            .ok_or_else(|| ExportError::ExportNotFound {
                export_id: export_id.to_owned(),
            })?;
        let state = record_state(record)?;
        if state != ExportState::Copying {
            return Err(ExportError::NotRecoverable {
                export_id: export_id.to_owned(),
                state,
            });
        }
        Ok(CopyingRecovery::ReconcileRequired {
            export_id: record.export_id.clone(),
            destination_path_reference: record.destination_path_reference.clone(),
            source_artifact_hash: record.source_artifact_hash.clone(),
            byte_count: record.byte_count,
            guidance: format!(
                "inspect {}: if a file exists, hash it and compare with the recorded source hash {} ({} bytes); build spec §78.2 has no restart edge out of COPYING, so an authority decision is required before any retry",
                record.destination_path_reference, record.source_artifact_hash, record.byte_count
            ),
        })
    }

    /// Verify a copy that reported success.
    ///
    /// The record is still `COPYING` on entry. Build spec §78.2 admits
    /// `COPYING -> COPIED` only when the copy completed *and* post-copy hash
    /// comparison is available, so the destination is inspected first: an
    /// unobservable destination is an indeterminate outcome that enters
    /// `UNKNOWN` (reconcilable) rather than a `COPIED` record that can never
    /// be reconciled.
    fn verify_copied(
        &self,
        mut record: ExportVerificationRecord,
        destination: &Path,
        source_len: u64,
    ) -> Result<ExportVerificationRecord, ExportError> {
        let Some(metadata) = fs::metadata(destination)
            .ok()
            .filter(std::fs::Metadata::is_file)
        else {
            return into_unknown(
                record,
                "copy reported success but no destination file was observed",
            );
        };
        let Ok(destination_hash) = content_hash_file(destination) else {
            return into_unknown(
                record,
                "copy reported success but the destination could not be read",
            );
        };
        record = advance(record, ExportState::Copied)?;
        let destination_len = metadata.len();
        record.destination_hash.clone_from(&destination_hash);
        record.destination_file_identity = file_identity(destination, destination_len);
        if let Ok(bytes) = u32::try_from(destination_len) {
            record.byte_count = bytes;
        }
        if destination_hash == record.source_artifact_hash && destination_len == source_len {
            record.post_copy_check = format!(
                "post-copy sha256 match {destination_hash}; {destination_len} bytes; destination identity recorded"
            );
            record.verified_at = now_rfc3339();
            record.evidence_id = format!("EV-EXPORT-{}", record.export_id);
            advance(record, ExportState::Verified)
        } else {
            record.post_copy_check = format!(
                "post-copy mismatch: source {} ({source_len} bytes), destination {destination_hash} ({destination_len} bytes)",
                record.source_artifact_hash
            );
            record.failure_evidence_id = format!("EV-EXPORT-{}-VERIFY", record.export_id);
            advance(record, ExportState::Failed)
        }
    }

    fn blocked(
        &mut self,
        request: &ExportRequest,
        admission: Option<&PackagingAdmission>,
        fingerprint: &str,
        destination_reference: &str,
        reason: &str,
    ) -> Result<ExportOutcome, ExportError> {
        let record = blocked_record(
            request,
            admission,
            fingerprint,
            destination_reference,
            reason,
        )?;
        self.persist(record.clone());
        Ok(ExportOutcome {
            record,
            replayed: false,
        })
    }

    fn persist(&mut self, record: ExportVerificationRecord) {
        self.idempotency
            .entry(record.idempotency_key.clone())
            .or_insert_with(|| (record.request_fingerprint.clone(), record.export_id.clone()));
        self.records.insert(record.export_id.clone(), record);
    }
}

/// Apply one permitted transition, or fail.
fn advance(
    mut record: ExportVerificationRecord,
    next: ExportState,
) -> Result<ExportVerificationRecord, ExportError> {
    let current = record_state(&record)?;
    record.export_operation_state = current.transition(next)?.as_str().to_owned();
    Ok(record)
}

/// Move a record whose copy outcome is indeterminate into `UNKNOWN`.
fn into_unknown(
    mut record: ExportVerificationRecord,
    reason: &str,
) -> Result<ExportVerificationRecord, ExportError> {
    record.reconciliation_reference = format!("RECON-{}", record.export_id);
    record.failure_evidence_id = format!("EV-EXPORT-{}-UNKNOWN", record.export_id);
    record.post_copy_check = reason.to_owned();
    advance(record, ExportState::Unknown)
}
