//! The `artifact.export` command: the canonical local deployment export
//! (build spec §78, technical architecture §83; ADR-203).
//!
//! The command is the admission boundary for a deployment export:
//!
//! 1. it runs [`AndroidArtifactInspector`] on the source artifact and admits
//!    only the record that inspection produced; a caller-supplied record is
//!    compared against it, never trusted;
//! 2. it evaluates the source read and the destination write through
//!    [`PolicyEngine`], recording a durable `BLOCKED` record (or an
//!    approval-required one) instead of copying when policy does not allow;
//! 3. it hands an admitted request to a [`LocalArtifactExporter`] living on a
//!    dedicated thread, which owns the copy lifecycle; and
//! 4. it rehydrates the exporter's durable record index from the ledger's
//!    `artifact.export.*` events, so a restart cannot forget an unresolved
//!    prior attempt or replay an idempotent request as new work.
//!
//! The approved destination root is supervisor configuration
//! ([`ExportService::new`]), never a payload field.
//!
//! The exporter is not `Send` (it owns a boxed copy primitive), while the
//! supervisor's shared state must be. The [`ExportService`] therefore owns a
//! single export thread and talks to it over a channel; the command thread
//! only ever sees the channel, and the exporter's durable records and
//! idempotency index stay on the one thread that touches them.
//!
//! The command never turns a partial result into success. A record in
//! `UNKNOWN`, `RECONCILING`, or `COPYING` is returned as unresolved with
//! `"resolved": false`; only `VERIFIED` is a completed export, and the caller
//! can resolve an `UNKNOWN` record with `"operation": "reconcile"`.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc;

use nirman_artifacts::{
    AndroidArtifactInspectionRecord, AndroidArtifactInspector, ArtifactKind, DestinationKind,
    ExportError, ExportOutcome, ExportRequest, ExportState, InspectionRequest, InspectionResult,
    LocalArtifactExporter, admit_packaging_profile, approve_local_destination, content_hash_file,
    file_identity, now_rfc3339, record_state,
};
use nirman_control_plane::{Ledger, LedgerError};
use nirman_domain::{ExportVerificationRecord, PackagingProfile};
use nirman_ipc::UICommandEnvelope;
use nirman_policy::{PolicyDecision, PolicyEngine, PolicyOutcome, PolicyRequest, RiskClass};
use serde_json::{Value, json};

/// A failure of the export command, before it becomes a typed UI error.
#[derive(Debug)]
pub enum ExportCommandError {
    /// The payload is absent, malformed, or inconsistent.
    Invalid {
        /// The stable code for logs and typed errors.
        code: &'static str,
        /// A safe message that names no secret.
        message: String,
    },
    /// The exporter rejected the request.
    Export(ExportError),
    /// The export thread stopped before it answered.
    Service(String),
    /// The ledger rejected the durable event.
    Ledger(LedgerError),
}

impl fmt::Display for ExportCommandError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid { code, message } => write!(formatter, "{code}: {message}"),
            Self::Export(error) => write!(formatter, "{error}"),
            Self::Service(message) => formatter.write_str(message),
            Self::Ledger(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for ExportCommandError {}

impl From<LedgerError> for ExportCommandError {
    fn from(value: LedgerError) -> Self {
        Self::Ledger(value)
    }
}

fn invalid(code: &'static str, message: impl Into<String>) -> ExportCommandError {
    ExportCommandError::Invalid {
        code,
        message: message.into(),
    }
}

/// One unit of work for the export thread.
enum ExportOperation {
    /// Create and advance a durable record for this request.
    Export(Box<ExportRequest>),
    /// Resolve an `UNKNOWN` record by inspecting its destination.
    Reconcile(String),
}

/// A request sent to the export thread, with its reply channel and the
/// durable records the ledger already holds for the project.
struct ExportJob {
    operation: ExportOperation,
    prior_records: Vec<ExportVerificationRecord>,
    reply: mpsc::Sender<Result<ExportOutcome, ExportError>>,
}

/// The single-threaded owner of every [`LocalArtifactExporter`].
///
/// The approved destination root is fixed when the service is created. It is
/// supervisor configuration: a command payload can name a destination, but it
/// can never choose the root that destination must stay inside. Production
/// passes the documented default (`<LOCALAPPDATA>\Nirman\exports`); a test
/// overrides it by constructing the service with a temporary root.
pub struct ExportService {
    approved_root: PathBuf,
    sender: Mutex<mpsc::Sender<ExportJob>>,
}

impl ExportService {
    /// Start the export thread for `approved_root`.
    ///
    /// # Panics
    ///
    /// Panics when the operating system refuses to start the thread; there is
    /// no export service without it.
    #[must_use]
    pub fn new(approved_root: impl Into<PathBuf>) -> Self {
        let approved_root = approved_root.into();
        let thread_root = approved_root.clone();
        let (sender, receiver) = mpsc::channel::<ExportJob>();
        std::thread::Builder::new()
            .name("nirman-artifact-export".to_owned())
            .spawn(move || {
                let mut exporter = LocalArtifactExporter::new(&thread_root);
                let mut shadow = ExporterShadow::default();
                while let Ok(job) = receiver.recv() {
                    // The ledger is the durable truth; the shadow is refreshed
                    // from it before every operation so a restart loses nothing.
                    shadow.absorb(job.prior_records);
                    let outcome = match &job.operation {
                        ExportOperation::Export(request) => {
                            match shadow.gate(request, &thread_root) {
                                Some(outcome) => outcome,
                                None => exporter.export(request),
                            }
                        }
                        ExportOperation::Reconcile(export_id) => {
                            match exporter.reconcile(export_id) {
                                // The exporter has no memory across a restart;
                                // the rehydrated record is reconciled from the
                                // durable index instead.
                                Err(ExportError::ExportNotFound { .. }) => {
                                    shadow.reconcile(export_id)
                                }
                                other => other,
                            }
                        }
                    };
                    if let Ok(outcome) = &outcome {
                        shadow.observe(&outcome.record);
                    }
                    // A closed reply channel means the caller is gone; the
                    // exporter state is still consistent, so keep serving.
                    let _ = job.reply.send(outcome);
                }
            })
            .expect("the artifact export thread starts");

        Self {
            approved_root,
            sender: Mutex::new(sender),
        }
    }

    /// The configured destination root, canonicalized.
    ///
    /// # Errors
    ///
    /// Returns an invalid-command error when the configured root is not an
    /// absolute, existing directory.
    pub fn approved_root(&self) -> Result<PathBuf, ExportCommandError> {
        let root = &self.approved_root;
        if !root.is_absolute() {
            return Err(invalid(
                "INVALID_CONFIG",
                format!(
                    "the configured export root '{}' must be an absolute path",
                    root.display()
                ),
            ));
        }
        let canonical = std::fs::canonicalize(root).map_err(|_| {
            invalid(
                "INVALID_CONFIG",
                format!(
                    "the configured export root '{}' does not exist",
                    root.display()
                ),
            )
        })?;
        if !canonical.is_dir() {
            return Err(invalid(
                "INVALID_CONFIG",
                format!(
                    "the configured export root '{}' is not a directory",
                    root.display()
                ),
            ));
        }
        Ok(canonical)
    }

    /// Run one operation on the export thread and wait for its answer.
    fn submit(
        &self,
        operation: ExportOperation,
        prior_records: Vec<ExportVerificationRecord>,
    ) -> Result<ExportOutcome, ExportCommandError> {
        let (reply, answer) = mpsc::channel();
        let job = ExportJob {
            operation,
            prior_records,
            reply,
        };
        {
            let sender = self.sender.lock().expect("export sender mutex");
            sender.send(job).map_err(|_| {
                ExportCommandError::Service(
                    "the artifact export service stopped before the request was queued".to_owned(),
                )
            })?;
        }
        answer
            .recv()
            .map_err(|_| {
                ExportCommandError::Service(
                    "the artifact export service stopped before it answered".to_owned(),
                )
            })?
            .map_err(ExportCommandError::Export)
    }

    /// Export a verified artifact, or record why admission refused it.
    fn export(
        &self,
        request: ExportRequest,
        prior_records: Vec<ExportVerificationRecord>,
    ) -> Result<ExportOutcome, ExportCommandError> {
        self.submit(ExportOperation::Export(Box::new(request)), prior_records)
    }

    /// Resolve an `UNKNOWN` record by inspecting its destination.
    fn reconcile(
        &self,
        export_id: String,
        prior_records: Vec<ExportVerificationRecord>,
    ) -> Result<ExportOutcome, ExportCommandError> {
        self.submit(ExportOperation::Reconcile(export_id), prior_records)
    }
}

/// The exporter's durable facts, re-derived from the ledger.
///
/// `LocalArtifactExporter` keeps its records and idempotency index in memory
/// and exposes no rehydration API, so the command layer keeps the same index
/// of the durable records. It is fed from the ledger's `artifact.export.*`
/// events before every operation and from every outcome this process
/// produces, so a restarted supervisor still recognizes an unresolved prior
/// attempt, still replays an idempotent request, and can still reconcile a
/// record the fresh exporter never saw.
#[derive(Default)]
struct ExporterShadow {
    /// export id -> its durable record.
    records: BTreeMap<String, ExportVerificationRecord>,
    /// idempotency key -> (request fingerprint, export id).
    idempotency: BTreeMap<String, (String, String)>,
}

impl ExporterShadow {
    /// Load durable records, keeping the latest state of each export.
    ///
    /// The events arrive in sequence order, so a later record for the same
    /// export id supersedes an earlier one. A terminal record is never
    /// reopened (BS §78.2), so an older non-terminal duplicate cannot replace
    /// it either.
    fn absorb(&mut self, records: Vec<ExportVerificationRecord>) {
        for record in records {
            self.idempotency
                .entry(record.idempotency_key.clone())
                .or_insert_with(|| (record.request_fingerprint.clone(), record.export_id.clone()));
            let keep_existing = self.records.get(&record.export_id).is_some_and(|existing| {
                record_state(existing).is_ok_and(|state| state.is_terminal())
                    && !record_state(&record).is_ok_and(|state| state.is_terminal())
            });
            if !keep_existing {
                self.records.insert(record.export_id.clone(), record);
            }
        }
    }

    /// Record an outcome this process produced.
    fn observe(&mut self, record: &ExportVerificationRecord) {
        self.idempotency.insert(
            record.idempotency_key.clone(),
            (record.request_fingerprint.clone(), record.export_id.clone()),
        );
        self.records
            .insert(record.export_id.clone(), record.clone());
    }

    /// Refuse an export the durable index already answers: a repeated
    /// idempotency key replays its record, and a destination whose prior
    /// attempt is unresolved is never written again.
    fn gate(
        &mut self,
        request: &ExportRequest,
        approved_root: &Path,
    ) -> Option<Result<ExportOutcome, ExportError>> {
        if let Some((fingerprint, export_id)) = self.idempotency.get(&request.idempotency_key) {
            if fingerprint != &request.fingerprint() {
                return Some(Err(ExportError::IdempotencyConflict {
                    idempotency_key: request.idempotency_key.clone(),
                }));
            }
            return Some(match self.records.get(export_id) {
                Some(record) => Ok(ExportOutcome {
                    record: record.clone(),
                    replayed: true,
                }),
                None => Err(ExportError::ExportNotFound {
                    export_id: export_id.clone(),
                }),
            });
        }

        let destination =
            approve_local_destination(approved_root, &request.destination_path).ok()?;
        let destination_reference = destination.display().to_string();
        let prior = self.records.values().find(|record| {
            record.destination_path_reference == destination_reference
                && matches!(
                    ExportState::parse(&record.export_operation_state),
                    Some(ExportState::Unknown | ExportState::Reconciling | ExportState::Copying)
                )
        })?;
        let error = ExportError::UnresolvedPriorAttempt {
            destination: destination_reference.clone(),
            prior_export_id: prior.export_id.clone(),
        };
        let record = refused_record(
            request,
            &error.to_string(),
            &request.policy_decision_id,
            "UNRESOLVED",
        );
        self.observe(&record);
        Some(Ok(ExportOutcome {
            record,
            replayed: false,
        }))
    }

    /// Reconcile a durable `UNKNOWN` record the fresh exporter does not hold.
    fn reconcile(&mut self, export_id: &str) -> Result<ExportOutcome, ExportError> {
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

        let mut record = advance_state(record, ExportState::Reconciling)?;
        self.observe(&record);

        let destination = PathBuf::from(&record.destination_path_reference);
        let next = match std::fs::metadata(&destination) {
            Ok(metadata) if metadata.is_file() => match content_hash_file(&destination) {
                Ok(destination_hash) => {
                    let destination_len = metadata.len();
                    let recorded_hash = record.source_artifact_hash.clone();
                    let recorded_len = u64::from(record.byte_count);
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
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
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

        record = advance_state(record, next)?;
        self.observe(&record);
        Ok(ExportOutcome {
            record,
            replayed: false,
        })
    }
}

/// Apply one permitted transition to a record, or fail.
fn advance_state(
    mut record: ExportVerificationRecord,
    next: ExportState,
) -> Result<ExportVerificationRecord, ExportError> {
    let current = record_state(&record)?;
    record.export_operation_state = current.transition(next)?.as_str().to_owned();
    Ok(record)
}

/// One required non-empty string field.
fn required_text(payload: &Value, key: &str) -> Result<String, ExportCommandError> {
    match payload.get(key) {
        None | Some(Value::Null) => Err(invalid("INVALID_ARGS", format!("'{key}' is required"))),
        Some(Value::String(value)) if value.trim().is_empty() => Err(invalid(
            "INVALID_ARGS",
            format!("'{key}' must not be empty"),
        )),
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(invalid("INVALID_ARGS", format!("'{key}' must be a string"))),
    }
}

/// The first present string among `keys`, trimmed of nothing.
fn aliased_text(payload: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| payload.get(*key).and_then(Value::as_str).map(str::to_owned))
}

/// A required field that accepts either of two canonical spellings.
fn required_aliased(
    payload: &Value,
    keys: &[&str],
    label: &str,
) -> Result<String, ExportCommandError> {
    match aliased_text(payload, keys) {
        Some(value) if !value.trim().is_empty() => Ok(value),
        Some(_) => Err(invalid(
            "INVALID_ARGS",
            format!("'{label}' must not be empty"),
        )),
        None => Err(invalid("INVALID_ARGS", format!("'{label}' is required"))),
    }
}

/// A string array; a non-array or a non-string entry is a payload error.
fn string_list(value: Option<&Value>, key: &str) -> Result<Vec<String>, ExportCommandError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = value.as_array().ok_or_else(|| {
        invalid(
            "INVALID_ARGS",
            format!("'{key}' must be an array of strings"),
        )
    })?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let text = item.as_str().ok_or_else(|| {
            invalid(
                "INVALID_ARGS",
                format!("every entry of '{key}' must be a string"),
            )
        })?;
        out.push(text.to_owned());
    }
    Ok(out)
}

/// An optional unsigned integer field that must fit `u32`.
fn optional_u32(value: &Value, key: &str) -> Result<Option<u32>, ExportCommandError> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(number) => number
            .as_u64()
            .and_then(|number| u32::try_from(number).ok())
            .map(Some)
            .ok_or_else(|| invalid("INVALID_ARGS", format!("'{key}' must be a 32-bit integer"))),
    }
}

/// The canonical `PackagingProfile` from the payload object.
fn packaging_profile(payload: &Value) -> Result<PackagingProfile, ExportCommandError> {
    let object = payload
        .get("packagingProfile")
        .ok_or_else(|| invalid("INVALID_ARGS", "'packagingProfile' is required"))?;
    if !object.is_object() {
        return Err(invalid(
            "INVALID_ARGS",
            "'packagingProfile' must be an object with the canonical PackagingProfile fields",
        ));
    }
    Ok(PackagingProfile {
        build_variant: object
            .get("buildVariant")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        profile_id: required_text(object, "profileId")?,
        reproducibility_policy: object
            .get("reproducibilityPolicy")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        required_artifacts: string_list(object.get("requiredArtifacts"), "requiredArtifacts")?,
        required_evidence_kinds: string_list(
            object.get("requiredEvidenceKinds"),
            "requiredEvidenceKinds",
        )?,
        required_installability_checks: string_list(
            object.get("requiredInstallabilityChecks"),
            "requiredInstallabilityChecks",
        )?,
        signing_policy: object
            .get("signingPolicy")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
    })
}

/// The artifact kind token.
fn artifact_kind(payload: &Value) -> Result<ArtifactKind, ExportCommandError> {
    let token = required_text(payload, "artifactKind")?;
    ArtifactKind::parse(&token).ok_or_else(|| {
        invalid(
            "INVALID_ARGS",
            format!("'{token}' is not an artifact kind; expected APK, AAB, or SOURCE"),
        )
    })
}

/// The destination class; the local Windows filesystem unless declared.
fn destination_kind(payload: &Value) -> Result<DestinationKind, ExportCommandError> {
    let Some(token) = payload.get("destinationKind").and_then(Value::as_str) else {
        return Ok(DestinationKind::LocalWindowsFilesystem);
    };
    match token.trim().to_ascii_uppercase().as_str() {
        "LOCAL_WINDOWS_FILESYSTEM" => Ok(DestinationKind::LocalWindowsFilesystem),
        "USER_APPROVED_SOURCE_LOCATION" => Ok(DestinationKind::UserApprovedSourceLocation),
        other => Err(invalid(
            "INVALID_ARGS",
            format!(
                "'{other}' is not a destination kind; expected LOCAL_WINDOWS_FILESYSTEM or USER_APPROVED_SOURCE_LOCATION"
            ),
        )),
    }
}

/// The declared risk class, when the caller supplies one.
///
/// A declared class can only raise the risk the engine uses: the engine
/// classifies the request itself and takes the larger of the two.
fn declared_risk(payload: &Value) -> Result<RiskClass, ExportCommandError> {
    let Some(token) = payload.get("riskClass").and_then(Value::as_str) else {
        return Ok(RiskClass::ROUTINE);
    };
    let token = token.trim().to_ascii_uppercase();
    RiskClass::ALL
        .into_iter()
        .find(|risk| risk.as_str() == token)
        .ok_or_else(|| {
            invalid(
                "INVALID_ARGS",
                format!(
                    "'{token}' is not a risk class; expected ROUTINE, REVIEWABLE, PRIVILEGED, or HARD_GATED"
                ),
            )
        })
}

/// The canonical `AndroidArtifactInspectionRecord` supplied as evidence.
///
/// The record is what a caller claims the inspection authority produced. The
/// command compares it against its own inspection; it never admits it.
fn inspection(
    payload: &Value,
) -> Result<Option<AndroidArtifactInspectionRecord>, ExportCommandError> {
    let Some(object) = payload.get("inspection") else {
        return Ok(None);
    };
    if object.is_null() {
        return Ok(None);
    }
    if !object.is_object() {
        return Err(invalid(
            "INVALID_ARGS",
            "'inspection' must be an AndroidArtifactInspectionRecord object",
        ));
    }
    let kind_token = required_text(object, "artifactKind")?;
    let kind = ArtifactKind::parse(&kind_token).ok_or_else(|| {
        invalid(
            "INVALID_ARGS",
            format!("inspection artifactKind '{kind_token}' is unknown"),
        )
    })?;
    let result_token = required_text(object, "result")?;
    let result = InspectionResult::parse(&result_token).ok_or_else(|| {
        invalid(
            "INVALID_ARGS",
            format!("inspection result '{result_token}' is not PASS, FAIL, or BLOCKED"),
        )
    })?;

    Ok(Some(AndroidArtifactInspectionRecord {
        inspection_id: required_text(object, "inspectionId")?,
        artifact_id: required_text(object, "artifactId")?,
        artifact_fingerprint: required_text(object, "artifactFingerprint")?,
        project_revision_id: object
            .get("projectRevisionId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        toolchain_lock_id: object
            .get("toolchainLockId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        artifact_kind: kind,
        package_name: object
            .get("packageName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        version_code: optional_u32(object, "versionCode")?,
        version_name: object
            .get("versionName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        min_sdk: optional_u32(object, "minSdk")?,
        target_sdk: optional_u32(object, "targetSdk")?,
        signing_identity_ref: object
            .get("signingIdentityRef")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        manifest_digest: object
            .get("manifestDigest")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        dex_digests: string_list(object.get("dexDigests"), "dexDigests")?,
        resource_table_digest: object
            .get("resourceTableDigest")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        native_library_inventory: string_list(
            object.get("nativeLibraryInventory"),
            "nativeLibraryInventory",
        )?,
        abi_inventory: string_list(object.get("abiInventory"), "abiInventory")?,
        permission_inventory: string_list(
            object.get("permissionInventory"),
            "permissionInventory",
        )?,
        exported_component_inventory: string_list(
            object.get("exportedComponentInventory"),
            "exportedComponentInventory",
        )?,
        asset_manifest_comparison: object
            .get("assetManifestComparison")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        embedded_secret_findings: string_list(
            object.get("embeddedSecretFindings"),
            "embeddedSecretFindings",
        )?,
        debuggable: object.get("debuggable").and_then(Value::as_bool),
        backup_policy: object
            .get("backupPolicy")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        cleartext_policy: object
            .get("cleartextPolicy")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        unexpected_entries: string_list(object.get("unexpectedEntries"), "unexpectedEntries")?,
        sbom_ref: object
            .get("sbomRef")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        result,
        evidence_ids: string_list(object.get("evidenceIds"), "evidenceIds")?,
        inspected_at: object
            .get("inspectedAt")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
    }))
}

/// Inspect the source artifact and return the record the inspection produced.
///
/// Source access is not an inspectable artifact, so `SOURCE` exports carry no
/// inspection and are blocked later as source access only. Every other kind is
/// inspected here. A caller-supplied record, when present, is compared against
/// the produced one on the fields that bind it to the artifact; a disagreement
/// is a payload error, never a reason to trust the caller's record.
fn inspected_artifact(
    payload: &Value,
    export_id: &str,
    artifact_id: &str,
    kind: ArtifactKind,
    source_path: &Path,
    source_revision: &str,
    signing_identity_binding_id: &str,
) -> Result<Option<AndroidArtifactInspectionRecord>, ExportCommandError> {
    if kind == ArtifactKind::Source {
        return Ok(None);
    }
    let claimed = inspection(payload)?;
    let inspection_id = claimed.as_ref().map_or_else(
        || format!("inspection-{export_id}"),
        |record| record.inspection_id.clone(),
    );
    let mut request = InspectionRequest::new(
        inspection_id,
        artifact_id.to_owned(),
        kind,
        source_path.to_path_buf(),
    );
    request.project_revision_id = source_revision.to_owned();
    request.toolchain_lock_id = payload
        .get("toolchainLockId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    request.signing_identity_ref = signing_identity_binding_id.to_owned();
    request.sbom_ref = payload
        .get("sbomRef")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();

    let outcome = AndroidArtifactInspector::new()
        .inspect(&request)
        .map_err(ExportCommandError::Export)?;

    if let Some(claimed) = &claimed {
        let comparisons = [
            (
                "inspectionId",
                outcome.record.inspection_id.as_str(),
                claimed.inspection_id.as_str(),
            ),
            (
                "artifactId",
                outcome.record.artifact_id.as_str(),
                claimed.artifact_id.as_str(),
            ),
            (
                "artifactKind",
                outcome.record.artifact_kind.as_str(),
                claimed.artifact_kind.as_str(),
            ),
            (
                "artifactFingerprint",
                outcome.record.artifact_fingerprint.as_str(),
                claimed.artifact_fingerprint.as_str(),
            ),
            (
                "result",
                outcome.record.result.as_str(),
                claimed.result.as_str(),
            ),
        ];
        for (field, observed, supplied) in comparisons {
            if observed != supplied {
                let detail = match &outcome.verdict {
                    nirman_artifacts::InspectionVerdict::Admissible => String::new(),
                    nirman_artifacts::InspectionVerdict::Blocked { reason } => {
                        format!(" ({reason})")
                    }
                };
                return Err(invalid(
                    "INSPECTION_MISMATCH",
                    format!(
                        "the supplied inspection is not the inspection of this artifact: {field} is {supplied:?}, but inspection observed {observed:?}{detail}"
                    ),
                ));
            }
        }
    }

    Ok(Some(outcome.record))
}

/// Map and validate the payload into an [`ExportRequest`].
fn export_request(
    payload: &Value,
    idempotency_key: Option<&str>,
) -> Result<ExportRequest, ExportCommandError> {
    let export_id = required_text(payload, "exportId")?;
    let artifact_id = required_text(payload, "artifactId")?;
    let kind = artifact_kind(payload)?;
    let profile = packaging_profile(payload)?;
    let source_path = PathBuf::from(required_aliased(
        payload,
        &["sourcePath", "sourcePathReference"],
        "sourcePath",
    )?);
    let destination_path = PathBuf::from(required_aliased(
        payload,
        &["destinationPath", "destinationPathReference"],
        "destinationPath",
    )?);
    let destination_kind = destination_kind(payload)?;
    let declared_source_hash = required_aliased(
        payload,
        &["sourceArtifactHash", "declaredSourceHash"],
        "sourceArtifactHash",
    )?;
    let source_revision = required_text(payload, "sourceRevision")?;
    let checkpoint_id = required_text(payload, "checkpointId")?;
    let policy_decision_id = required_text(payload, "policyDecisionId")?;
    let signing_identity_binding_id = required_text(payload, "signingIdentityBindingId")?;
    let validation_decision_id = required_text(payload, "validationDecisionId")?;
    let promotion_decision_id = required_text(payload, "promotionDecisionId")?;
    let key = payload
        .get("idempotencyKey")
        .and_then(Value::as_str)
        .filter(|key| !key.trim().is_empty())
        .or(idempotency_key)
        .unwrap_or(&export_id)
        .to_owned();

    // The inspection runs here, inside the command. The record it admits is
    // the one the exporter evaluates; nothing the caller sent stands in for it.
    let inspection = inspected_artifact(
        payload,
        &export_id,
        &artifact_id,
        kind,
        &source_path,
        &source_revision,
        &signing_identity_binding_id,
    )?;

    let request = ExportRequest {
        export_id,
        artifact_id,
        artifact_kind: kind,
        packaging_profile: profile,
        source_path,
        destination_path,
        destination_kind,
        declared_source_hash,
        source_revision,
        checkpoint_id,
        policy_decision_id,
        signing_identity_binding_id,
        validation_decision_id,
        promotion_decision_id,
        idempotency_key: key,
        inspection,
    };

    // The fingerprint is derived from the request. A caller that supplies one
    // is asserting a premise about the request material; a disagreement means
    // the request is not the one that was admitted, so it is refused rather
    // than silently re-anchored.
    if let Some(claimed) = payload.get("requestFingerprint").and_then(Value::as_str) {
        let derived = request.fingerprint();
        if claimed.trim() != derived {
            return Err(invalid(
                "REQUEST_FINGERPRINT_MISMATCH",
                format!(
                    "the supplied requestFingerprint '{claimed}' does not describe this request (derived {derived})"
                ),
            ));
        }
    }
    Ok(request)
}

/// The canonical record as a JSON object with its camelCase field names.
fn record_json(record: &ExportVerificationRecord) -> Value {
    json!({
        "exportId": record.export_id,
        "artifactId": record.artifact_id,
        "sourcePathReference": record.source_path_reference,
        "destinationPathReference": record.destination_path_reference,
        "sourceArtifactHash": record.source_artifact_hash,
        "destinationHash": record.destination_hash,
        "byteCount": record.byte_count,
        "destinationFileIdentity": record.destination_file_identity,
        "exportOperationState": record.export_operation_state,
        "postCopyCheck": record.post_copy_check,
        "policyDecisionId": record.policy_decision_id,
        "packagingProfileId": record.packaging_profile_id,
        "artifactKind": record.artifact_kind,
        "sourceRevision": record.source_revision,
        "checkpointId": record.checkpoint_id,
        "sourceFileIdentity": record.source_file_identity,
        "requestFingerprint": record.request_fingerprint,
        "idempotencyKey": record.idempotency_key,
        "signingIdentityBindingId": record.signing_identity_binding_id,
        "validationDecisionId": record.validation_decision_id,
        "promotionDecisionId": record.promotion_decision_id,
        "reconciliationReference": record.reconciliation_reference,
        "failureEvidenceId": record.failure_evidence_id,
        "deploymentDelivery": record.deployment_delivery,
        "destinationKind": record.destination_kind,
        "evidenceId": record.evidence_id,
        "verifiedAt": record.verified_at,
    })
}

/// Read back one `ExportVerificationRecord` from a durable event payload.
fn record_from_event(payload: &Value) -> Option<ExportVerificationRecord> {
    let export = payload.get("export")?;
    let export_id = export.get("exportId")?.as_str()?.to_owned();
    let text = |key: &str| {
        export
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let count = |key: &str| {
        export
            .get(key)
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or(0)
    };
    Some(ExportVerificationRecord {
        artifact_id: text("artifactId"),
        artifact_kind: text("artifactKind"),
        byte_count: count("byteCount"),
        checkpoint_id: text("checkpointId"),
        deployment_delivery: text("deploymentDelivery"),
        destination_file_identity: text("destinationFileIdentity"),
        destination_hash: text("destinationHash"),
        destination_kind: text("destinationKind"),
        destination_path_reference: text("destinationPathReference"),
        evidence_id: text("evidenceId"),
        export_id,
        export_operation_state: text("exportOperationState"),
        failure_evidence_id: text("failureEvidenceId"),
        idempotency_key: text("idempotencyKey"),
        packaging_profile_id: text("packagingProfileId"),
        policy_decision_id: text("policyDecisionId"),
        post_copy_check: text("postCopyCheck"),
        promotion_decision_id: text("promotionDecisionId"),
        reconciliation_reference: text("reconciliationReference"),
        request_fingerprint: text("requestFingerprint"),
        signing_identity_binding_id: text("signingIdentityBindingId"),
        source_artifact_hash: text("sourceArtifactHash"),
        source_file_identity: text("sourceFileIdentity"),
        source_path_reference: text("sourcePathReference"),
        source_revision: text("sourceRevision"),
        validation_decision_id: text("validationDecisionId"),
        verified_at: text("verifiedAt"),
    })
}

/// Every durable export record the ledger holds for a project, in sequence
/// order.
fn durable_export_records(
    ledger: &Ledger,
    project_id: &str,
) -> Result<Vec<ExportVerificationRecord>, ExportCommandError> {
    let mut records = Vec::new();
    for event in ledger.events_after(project_id, 0)? {
        if !event.event_type.starts_with("artifact.export.") {
            continue;
        }
        let record = record_from_event(&event.payload).ok_or_else(|| {
            invalid(
                "EXPORT_RECORD_MALFORMED",
                format!(
                    "the durable event {} at sequence {} carries no readable export record",
                    event.event_type, event.sequence
                ),
            )
        })?;
        records.push(record);
    }
    Ok(records)
}

/// The event type for one record state.
fn event_type(state: ExportState) -> &'static str {
    match state {
        ExportState::Verified => "artifact.export.verified",
        ExportState::Failed => "artifact.export.failed",
        ExportState::Blocked => "artifact.export.blocked",
        _ => "artifact.export.unresolved",
    }
}

/// The delivery projection one export event carries (TA §81.1,
/// `nirman-schemas.md` §2.74).
///
/// The record stays nested under `export` because that is what a restart reads
/// it back from, and its delivery fields are carried flat beside it so a
/// projection built from this event reports the export state, the destination
/// kind, and the verification reference without unwrapping the record. Every
/// value is the export authority's own record field.
fn delivery_projection(record: &Value) -> Value {
    let mut payload = json!({ "export": record.clone() });
    if let (Some(target), Some(flat)) = (payload.as_object_mut(), record.as_object()) {
        for field in [
            "exportId",
            "artifactId",
            "exportOperationState",
            "deploymentDelivery",
            "destinationKind",
            "sourceArtifactHash",
            "postCopyCheck",
            "packagingProfileId",
            "evidenceId",
            "artifactKind",
            "sourceRevision",
            "verifiedAt",
        ] {
            if let Some(value) = flat.get(field) {
                target.insert(field.to_owned(), value.clone());
            }
        }
    }
    payload
}

/// Turn one exporter outcome into the command result, recording the durable
/// event exactly once.
///
/// A replayed outcome is the same durable record a prior command already
/// recorded, so it writes no second event. `event_type_override` lets an
/// approval-required record be distinguishable from a plain refusal while
/// keeping its canonical `BLOCKED` state.
fn finish_with(
    ledger: &Ledger,
    envelope: &UICommandEnvelope,
    outcome: ExportOutcome,
    event_type_override: Option<&str>,
) -> Result<Value, ExportCommandError> {
    let state = record_state(&outcome.record).map_err(ExportCommandError::Export)?;
    let record = record_json(&outcome.record);
    if !outcome.replayed {
        let task_id = envelope.payload.get("taskId").and_then(Value::as_str);
        let mut payload = delivery_projection(&record);
        if let Some(target) = payload.as_object_mut() {
            target.insert("state".to_owned(), json!(state.as_str()));
            target.insert("resolved".to_owned(), json!(state.is_terminal()));
        }
        ledger.record_event(
            &envelope.project_scope,
            event_type_override.unwrap_or_else(|| event_type(state)),
            task_id,
            payload,
        )?;
    }
    Ok(json!({
        "export": record,
        "state": state.as_str(),
        // UNKNOWN, RECONCILING, and COPYING are never presented as success.
        "resolved": state.is_terminal(),
        "replayed": outcome.replayed,
    }))
}

/// Turn one exporter outcome into the command result.
fn finish(
    ledger: &Ledger,
    envelope: &UICommandEnvelope,
    outcome: ExportOutcome,
) -> Result<Value, ExportCommandError> {
    finish_with(ledger, envelope, outcome, None)
}

/// A record for an export the command refused before any copy.
fn refused_record(
    request: &ExportRequest,
    reason: &str,
    policy_reference: &str,
    evidence_suffix: &str,
) -> ExportVerificationRecord {
    let delivery = match admit_packaging_profile(&request.packaging_profile) {
        Ok(admission) => admission
            .deployment_delivery(request.artifact_kind)
            .as_str(),
        Err(_) => match request.artifact_kind {
            ArtifactKind::Apk => "REQUIRED_APK",
            ArtifactKind::Aab => "DECLARED_AAB_OPTIONAL",
            ArtifactKind::Source => "SOURCE_ACCESS_ONLY",
        },
    };
    ExportVerificationRecord {
        export_id: request.export_id.clone(),
        artifact_id: request.artifact_id.clone(),
        source_path_reference: request.source_path.display().to_string(),
        destination_path_reference: request.destination_path.display().to_string(),
        source_artifact_hash: request.declared_source_hash.clone(),
        destination_hash: String::new(),
        byte_count: 0,
        destination_file_identity: String::new(),
        export_operation_state: ExportState::Blocked.as_str().to_owned(),
        post_copy_check: reason.to_owned(),
        policy_decision_id: policy_reference.to_owned(),
        packaging_profile_id: request.packaging_profile.profile_id.clone(),
        artifact_kind: request.artifact_kind.as_str().to_owned(),
        source_revision: request.source_revision.clone(),
        checkpoint_id: request.checkpoint_id.clone(),
        source_file_identity: String::new(),
        request_fingerprint: request.fingerprint(),
        idempotency_key: request.idempotency_key.clone(),
        signing_identity_binding_id: request.signing_identity_binding_id.clone(),
        validation_decision_id: request.validation_decision_id.clone(),
        promotion_decision_id: request.promotion_decision_id.clone(),
        reconciliation_reference: String::new(),
        failure_evidence_id: format!("EV-EXPORT-{}-{evidence_suffix}", request.export_id),
        deployment_delivery: delivery.to_owned(),
        destination_kind: request.destination_kind.as_str().to_owned(),
        evidence_id: String::new(),
        verified_at: String::new(),
    }
}

/// The stricter of two policy decisions (`DENY > ASK > ALLOW`).
fn stricter(left: PolicyDecision, right: PolicyDecision) -> PolicyDecision {
    fn rank(outcome: PolicyOutcome) -> u8 {
        match outcome {
            PolicyOutcome::Allow => 0,
            PolicyOutcome::Ask => 1,
            PolicyOutcome::Deny => 2,
        }
    }
    if rank(right.outcome) > rank(left.outcome) {
        right
    } else {
        left
    }
}

/// Evaluate the export's source read and destination write through the policy
/// authority.
///
/// The approved destination root is the workspace, so a destination inside it
/// is an ordinary workspace write; the source's directory is granted for the
/// read, so a build output elsewhere is reachable without widening the
/// destination. Protected and personal paths stay denied.
fn evaluate_export_policy(
    approved_root: &Path,
    request: &ExportRequest,
    risk: RiskClass,
) -> PolicyDecision {
    let mut engine = PolicyEngine::new(approved_root);
    if let Some(parent) = request.source_path.parent() {
        engine = engine.with_granted_external_path(parent);
    }
    let read = engine
        .evaluate(&PolicyRequest::read_file(request.source_path.clone()).with_risk_class(risk));
    let write = engine.evaluate(
        &PolicyRequest::write_file(request.destination_path.clone()).with_risk_class(risk),
    );
    stricter(read, write)
}

/// The safe description of a policy decision for a durable record.
fn policy_reason(decision: &PolicyDecision) -> String {
    format!(
        "policy {} (rule {}): {}",
        decision.outcome.as_str(),
        decision.matched_rule,
        decision.reason
    )
}

/// Serve `artifact.export` against the export service and the ledger.
///
/// `operation` is `export` by default; `reconcile` resolves an `UNKNOWN`
/// record by inspecting its destination and never retries the copy.
///
/// # Errors
///
/// Returns a typed command error for a malformed payload, an exporter refusal,
/// a stopped export service, or a failed durable event.
pub fn execute(
    ledger: &Ledger,
    service: &ExportService,
    envelope: &UICommandEnvelope,
) -> Result<Value, ExportCommandError> {
    let payload = &envelope.payload;
    let root = service.approved_root()?;
    let operation = payload
        .get("operation")
        .and_then(Value::as_str)
        .unwrap_or("export");
    match operation {
        "export" => {
            let risk = declared_risk(payload)?;
            let request = export_request(payload, envelope.idempotency_key.as_deref())?;
            let decision = evaluate_export_policy(&root, &request, risk);
            let prior_records = durable_export_records(ledger, &envelope.project_scope)?;
            match decision.outcome {
                PolicyOutcome::Allow => {
                    let outcome = service.export(request, prior_records)?;
                    finish(ledger, envelope, outcome)
                }
                PolicyOutcome::Deny => {
                    let record = refused_record(
                        &request,
                        &policy_reason(&decision),
                        &format!(
                            "policy:{}:{}",
                            decision.outcome.as_str(),
                            decision.matched_rule
                        ),
                        "POLICY",
                    );
                    finish(
                        ledger,
                        envelope,
                        ExportOutcome {
                            record,
                            replayed: false,
                        },
                    )
                }
                PolicyOutcome::Ask => {
                    let record = refused_record(
                        &request,
                        &format!(
                            "{}; the export requires explicit approval before any copy",
                            policy_reason(&decision)
                        ),
                        &format!(
                            "policy:{}:{}",
                            decision.outcome.as_str(),
                            decision.matched_rule
                        ),
                        "APPROVAL",
                    );
                    let mut value = finish_with(
                        ledger,
                        envelope,
                        ExportOutcome {
                            record,
                            replayed: false,
                        },
                        Some("artifact.export.approval_required"),
                    )?;
                    value["approvalRequired"] = json!(true);
                    Ok(value)
                }
            }
        }
        "reconcile" => {
            let export_id = required_text(payload, "exportId")?;
            let prior_records = durable_export_records(ledger, &envelope.project_scope)?;
            let outcome = service.reconcile(export_id, prior_records)?;
            finish(ledger, envelope, outcome)
        }
        other => Err(invalid(
            "INVALID_ARGS",
            format!("'{other}' is not an export operation; expected export or reconcile"),
        )),
    }
}

/// The response status a record state earns.
///
/// Only `VERIFIED` is a completed command; an unresolved state is `Accepted`
/// and a refused one is `Rejected` or `Failed`. An approval-required record is
/// `Accepted`: it waits for the user's decision, it is not a completion.
#[must_use]
pub fn response_status(value: &Value) -> nirman_ipc::UIResponseStatus {
    use nirman_ipc::UIResponseStatus;
    if value.get("approvalRequired").and_then(Value::as_bool) == Some(true) {
        return UIResponseStatus::Accepted;
    }
    match value.get("state").and_then(Value::as_str) {
        Some("VERIFIED") => UIResponseStatus::Completed,
        Some("FAILED") => UIResponseStatus::Failed,
        Some("BLOCKED") => UIResponseStatus::Rejected,
        _ => UIResponseStatus::Accepted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_artifacts::content_hash_file;
    use nirman_ipc::{SCHEMA_VERSION, resolve_command_kind};
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "nirman-supervisor-export-{label}-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn ledger() -> Ledger {
        Ledger::open_in_memory().expect("in-memory ledger")
    }

    fn envelope(payload: Value) -> UICommandEnvelope {
        UICommandEnvelope {
            schema_version: SCHEMA_VERSION,
            installation_id: "install".into(),
            user_scope: "user".into(),
            project_scope: "project".into(),
            command_kind: "artifact.export".into(),
            payload,
            expected_projection_revision: 0,
            idempotency_key: Some("envelope-key".into()),
            correlation_id: "corr-export".into(),
            causation_id: None,
            sensitive_field_policy: "default".into(),
        }
    }

    /// The CRC-32 of a byte slice, as a stored ZIP entry records it.
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    /// Write a minimal stored (uncompressed) ZIP archive.
    fn write_stored_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let mut body = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = u32::try_from(body.len()).expect("offset");
            let crc = crc32(data);
            let size = u32::try_from(data.len()).expect("size");
            let name_len = u16::try_from(name.len()).expect("name length");

            body.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            body.extend_from_slice(&20u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&crc.to_le_bytes());
            body.extend_from_slice(&size.to_le_bytes());
            body.extend_from_slice(&size.to_le_bytes());
            body.extend_from_slice(&name_len.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(name.as_bytes());
            body.extend_from_slice(data);

            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&name_len.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let central_offset = u32::try_from(body.len()).expect("central offset");
        let central_size = u32::try_from(central.len()).expect("central size");
        let count = u16::try_from(entries.len()).expect("entry count");
        body.extend_from_slice(&central);
        body.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&count.to_le_bytes());
        body.extend_from_slice(&count.to_le_bytes());
        body.extend_from_slice(&central_size.to_le_bytes());
        body.extend_from_slice(&central_offset.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        fs::write(path, body).expect("zip written");
    }

    /// Write a structurally valid APK whose inspection passes.
    fn write_apk(path: &Path, dex: &[u8]) {
        let manifest = br#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.example.app" android:debuggable="false"><application android:label="Fixture"/></manifest>"#;
        write_stored_zip(
            path,
            &[("AndroidManifest.xml", manifest), ("classes.dex", dex)],
        );
    }

    /// A source artifact with the inspection record bound to its bytes.
    fn fixture(root: &TempDir) -> (PathBuf, PathBuf, PathBuf, Value) {
        let approved = root.path().join("approved");
        fs::create_dir_all(&approved).expect("approved root");
        let source = root.path().join("app.apk");
        write_apk(&source, b"fixture dex bytes");
        let hash = content_hash_file(&source).expect("hash");
        let destination = approved.join("out.apk");
        let payload = json!({
            "exportId": "export-1",
            "artifactId": "artifact-1",
            "artifactKind": "APK",
            "packagingProfile": {
                "profileId": "profile-1",
                "requiredArtifacts": ["APK"],
            },
            "sourcePath": source,
            "destinationPath": destination,
            "sourceArtifactHash": hash,
            "sourceRevision": "rev-1",
            "checkpointId": "checkpoint-1",
            "policyDecisionId": "policy-1",
            "signingIdentityBindingId": "signing-1",
            "validationDecisionId": "validation-1",
            "promotionDecisionId": "promotion-1",
            "idempotencyKey": "idem-1",
            "inspection": {
                "inspectionId": "inspection-1",
                "artifactId": "artifact-1",
                "artifactFingerprint": hash,
                "artifactKind": "APK",
                "result": "PASS",
            },
        });
        (approved, source, destination, payload)
    }

    fn service(approved: &Path) -> ExportService {
        ExportService::new(approved)
    }

    #[test]
    fn a_verified_export_copies_the_bytes_and_records_one_event() {
        let root = TempDir::new("verified");
        let (approved, source, destination, payload) = fixture(&root);
        let ledger = ledger();
        let service = service(&approved);

        let value = execute(&ledger, &service, &envelope(payload)).expect("export");

        assert_eq!(value["state"], "VERIFIED");
        assert_eq!(value["resolved"], true);
        assert_eq!(value["replayed"], false);
        assert_eq!(value["export"]["exportOperationState"], "VERIFIED");
        assert_eq!(
            fs::read(&destination).expect("destination"),
            fs::read(&source).expect("source")
        );
        assert_eq!(
            value["export"]["destinationHash"],
            value["export"]["sourceArtifactHash"]
        );
        let events = ledger.events_after("project", 0).expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "artifact.export.verified");
        assert_eq!(
            response_status(&value),
            nirman_ipc::UIResponseStatus::Completed
        );
    }

    #[test]
    fn a_repeat_with_the_same_key_replays_without_a_second_copy_or_event() {
        let root = TempDir::new("replay");
        let (approved, _source, destination, payload) = fixture(&root);
        let ledger = ledger();
        let service = service(&approved);

        execute(&ledger, &service, &envelope(payload.clone())).expect("first");
        let second = execute(&ledger, &service, &envelope(payload)).expect("second");

        assert_eq!(second["replayed"], true);
        assert_eq!(second["state"], "VERIFIED");
        assert!(destination.exists());
        assert_eq!(ledger.events_after("project", 0).expect("events").len(), 1);
    }

    #[test]
    fn a_repeat_replays_from_the_ledger_after_a_restart() {
        let root = TempDir::new("restart-replay");
        let (approved, _source, destination, payload) = fixture(&root);
        let ledger = ledger();
        execute(&ledger, &service(&approved), &envelope(payload.clone())).expect("first");

        // A fresh service has an empty in-memory exporter; the ledger is the
        // only thing that can tell it the request already ran.
        let restarted = service(&approved);
        let second = execute(&ledger, &restarted, &envelope(payload)).expect("second");

        assert_eq!(second["replayed"], true);
        assert_eq!(second["state"], "VERIFIED");
        assert!(destination.exists());
        assert_eq!(ledger.events_after("project", 0).expect("events").len(), 1);
    }

    #[test]
    fn an_unresolved_prior_attempt_is_detected_after_a_restart() {
        let root = TempDir::new("restart-unresolved");
        let (approved, source, destination, payload) = fixture(&root);
        let ledger = ledger();
        let resolved_destination = fs::canonicalize(&approved)
            .expect("canonical root")
            .join("out.apk")
            .display()
            .to_string();
        let prior = ExportVerificationRecord {
            export_id: "prior-export".to_owned(),
            artifact_id: "artifact-1".to_owned(),
            source_path_reference: source.display().to_string(),
            destination_path_reference: resolved_destination,
            source_artifact_hash: content_hash_file(&source).expect("hash"),
            export_operation_state: "UNKNOWN".to_owned(),
            idempotency_key: "prior-key".to_owned(),
            request_fingerprint: "prior-fingerprint".to_owned(),
            byte_count: 3,
            ..ExportVerificationRecord::default()
        };
        ledger
            .record_event(
                "project",
                "artifact.export.unresolved",
                None,
                json!({
                    "export": record_json(&prior),
                    "state": "UNKNOWN",
                    "resolved": false,
                }),
            )
            .expect("prior event");

        let value = execute(&ledger, &service(&approved), &envelope(payload)).expect("blocked");

        assert_eq!(value["state"], "BLOCKED");
        assert!(
            value["export"]["postCopyCheck"]
                .as_str()
                .expect("reason")
                .contains("unreconciled export")
        );
        assert!(!destination.exists());
        let events = ledger.events_after("project", 0).expect("events");
        assert_eq!(
            events.last().expect("last").event_type,
            "artifact.export.blocked"
        );
    }

    #[test]
    fn a_restarted_service_can_reconcile_a_durable_unknown_record() {
        let root = TempDir::new("restart-reconcile");
        let (approved, source, destination, _payload) = fixture(&root);
        let ledger = ledger();
        fs::copy(&source, &destination).expect("copied destination");
        let hash = content_hash_file(&source).expect("hash");
        let len = fs::metadata(&source).expect("metadata").len();
        let prior = ExportVerificationRecord {
            export_id: "prior-export".to_owned(),
            artifact_id: "artifact-1".to_owned(),
            source_path_reference: source.display().to_string(),
            destination_path_reference: destination.display().to_string(),
            source_artifact_hash: hash,
            export_operation_state: "UNKNOWN".to_owned(),
            idempotency_key: "prior-key".to_owned(),
            request_fingerprint: "prior-fingerprint".to_owned(),
            byte_count: u32::try_from(len).expect("length"),
            ..ExportVerificationRecord::default()
        };
        ledger
            .record_event(
                "project",
                "artifact.export.unresolved",
                None,
                json!({ "export": record_json(&prior), "state": "UNKNOWN", "resolved": false }),
            )
            .expect("prior event");

        let value = execute(
            &ledger,
            &service(&approved),
            &envelope(json!({
                "operation": "reconcile",
                "exportId": "prior-export",
            })),
        )
        .expect("reconciled");

        assert_eq!(value["state"], "VERIFIED");
        assert_eq!(
            ledger
                .events_after("project", 0)
                .expect("events")
                .last()
                .expect("last")
                .event_type,
            "artifact.export.verified"
        );
    }

    #[test]
    fn the_approved_root_comes_from_the_service_not_the_payload() {
        let root = TempDir::new("configured-root");
        let (approved, _source, destination, mut payload) = fixture(&root);
        let elsewhere = root.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).expect("elsewhere");
        // A payload that names another root cannot move the boundary.
        payload["approvedDestinationRoot"] = json!(elsewhere);
        let ledger = ledger();

        let value = execute(&ledger, &service(&approved), &envelope(payload)).expect("export");

        assert_eq!(value["state"], "VERIFIED");
        assert!(destination.exists());
        assert!(!elsewhere.join("out.apk").exists());
    }

    #[test]
    fn a_destination_outside_the_approved_root_is_blocked_not_copied() {
        let root = TempDir::new("outside");
        let (approved, _source, _destination, mut payload) = fixture(&root);
        let elsewhere = root.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).expect("elsewhere");
        let escaped = elsewhere.join("out.apk");
        payload["destinationPath"] = json!(escaped);
        let ledger = ledger();

        let value =
            execute(&ledger, &service(&approved), &envelope(payload)).expect("blocked record");

        assert_eq!(value["state"], "BLOCKED");
        assert!(!escaped.exists());
        assert!(
            value["export"]["postCopyCheck"]
                .as_str()
                .expect("reason")
                .contains("outside the approved root")
        );
        assert_eq!(
            ledger.events_after("project", 0).expect("events")[0].event_type,
            "artifact.export.blocked"
        );
        assert_eq!(
            response_status(&value),
            nirman_ipc::UIResponseStatus::Rejected
        );
    }

    #[test]
    fn a_denied_policy_export_is_recorded_blocked_without_copying() {
        let root = TempDir::new("policy-deny");
        let (approved, _source, _destination, mut payload) = fixture(&root);
        let protected = approved.join(".ssh");
        fs::create_dir_all(&protected).expect("protected dir");
        let refused = protected.join("out.apk");
        payload["destinationPath"] = json!(refused);
        let ledger = ledger();

        let value = execute(&ledger, &service(&approved), &envelope(payload)).expect("blocked");

        assert_eq!(value["state"], "BLOCKED");
        assert_eq!(value["resolved"], true);
        assert!(!refused.exists());
        assert!(
            value["export"]["postCopyCheck"]
                .as_str()
                .expect("reason")
                .contains("policy DENY"),
            "{value}"
        );
        let events = ledger.events_after("project", 0).expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "artifact.export.blocked");
    }

    #[test]
    fn an_ask_policy_export_is_recorded_as_approval_required() {
        let root = TempDir::new("policy-ask");
        let (approved, _source, destination, mut payload) = fixture(&root);
        payload["riskClass"] = json!("PRIVILEGED");
        let ledger = ledger();

        let value = execute(&ledger, &service(&approved), &envelope(payload)).expect("ask");

        assert_eq!(value["state"], "BLOCKED");
        assert_eq!(value["approvalRequired"], true);
        assert!(!destination.exists());
        assert!(
            value["export"]["postCopyCheck"]
                .as_str()
                .expect("reason")
                .contains("requires explicit approval")
        );
        assert_eq!(
            response_status(&value),
            nirman_ipc::UIResponseStatus::Accepted
        );
        let events = ledger.events_after("project", 0).expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "artifact.export.approval_required");
    }

    #[test]
    fn a_uri_destination_is_rejected_as_external() {
        let root = TempDir::new("uri");
        let (approved, _source, _destination, mut payload) = fixture(&root);
        payload["destinationPath"] = json!("https://example.com/out.apk");
        let ledger = ledger();

        let value =
            execute(&ledger, &service(&approved), &envelope(payload)).expect("blocked record");

        assert_eq!(value["state"], "BLOCKED", "{value}");
        let reason = value["export"]["postCopyCheck"].as_str().expect("reason");
        // The destination is refused before any copy: either the policy engine
        // denies the uninspectable path, or the exporter rejects the URI as a
        // non-local destination.
        assert!(
            reason.contains("not the local Windows filesystem") || reason.contains("policy DENY"),
            "{value}"
        );
    }

    #[test]
    fn a_source_that_is_not_the_verified_artifact_is_blocked() {
        let root = TempDir::new("tampered");
        let (approved, source, _destination, mut payload) = fixture(&root);
        // A different, still inspectable artifact: the inspection passes, but
        // its bytes are not the verified artifact the payload declares.
        write_apk(&source, b"different dex bytes after the build");
        payload
            .as_object_mut()
            .expect("object")
            .remove("inspection");
        let ledger = ledger();

        let value =
            execute(&ledger, &service(&approved), &envelope(payload)).expect("blocked record");

        assert_eq!(value["state"], "BLOCKED");
        assert!(
            value["export"]["postCopyCheck"]
                .as_str()
                .expect("reason")
                .contains("not the verified artifact")
        );
    }

    #[test]
    fn a_supplied_inspection_that_does_not_match_the_artifact_is_refused() {
        let root = TempDir::new("forged-inspection");
        let (approved, _source, _destination, mut payload) = fixture(&root);
        payload["inspection"]["artifactFingerprint"] = json!("0".repeat(64));
        let ledger = ledger();

        let error = execute(&ledger, &service(&approved), &envelope(payload)).expect_err("refused");

        assert!(matches!(
            error,
            ExportCommandError::Invalid {
                code: "INSPECTION_MISMATCH",
                ..
            }
        ));
        assert!(
            ledger
                .events_after("project", 0)
                .expect("events")
                .is_empty()
        );
    }

    #[test]
    fn an_inspection_that_does_not_pass_blocks_a_deployment_export() {
        let root = TempDir::new("failed-inspection");
        let (approved, source, _destination, mut payload) = fixture(&root);
        fs::write(&source, b"not an apk at all").expect("uninspectable source");
        // Keep the declared hash honest so admission reaches the inspection
        // check instead of stopping at the source-hash comparison.
        payload["sourceArtifactHash"] = json!(content_hash_file(&source).expect("hash"));
        payload
            .as_object_mut()
            .expect("object")
            .remove("inspection");
        let ledger = ledger();

        let value =
            execute(&ledger, &service(&approved), &envelope(payload)).expect("blocked record");

        assert_eq!(value["state"], "BLOCKED");
        assert!(
            value["export"]["postCopyCheck"]
                .as_str()
                .expect("reason")
                .contains("does not admit export")
        );
    }

    #[test]
    fn source_access_is_not_deployment_delivery() {
        let root = TempDir::new("source");
        let (approved, _source, _destination, mut payload) = fixture(&root);
        payload["artifactKind"] = json!("SOURCE");
        payload
            .as_object_mut()
            .expect("object")
            .remove("inspection");
        let ledger = ledger();

        let value =
            execute(&ledger, &service(&approved), &envelope(payload)).expect("blocked record");

        assert_eq!(value["state"], "BLOCKED");
        assert_eq!(value["export"]["deploymentDelivery"], "SOURCE_ACCESS_ONLY");
    }

    #[test]
    fn an_absent_admission_reference_is_an_invalid_payload() {
        let root = TempDir::new("missing-field");
        let (approved, _source, _destination, mut payload) = fixture(&root);
        payload
            .as_object_mut()
            .expect("object")
            .remove("promotionDecisionId");
        let ledger = ledger();

        let error =
            execute(&ledger, &service(&approved), &envelope(payload)).expect_err("rejected");
        assert!(matches!(
            error,
            ExportCommandError::Invalid {
                code: "INVALID_ARGS",
                ..
            }
        ));
        assert!(
            ledger
                .events_after("project", 0)
                .expect("events")
                .is_empty()
        );
    }

    #[test]
    fn a_claimed_fingerprint_that_does_not_match_is_refused() {
        let root = TempDir::new("fingerprint");
        let (approved, _source, _destination, mut payload) = fixture(&root);
        payload["requestFingerprint"] = json!("not-the-derived-fingerprint");
        let ledger = ledger();

        let error =
            execute(&ledger, &service(&approved), &envelope(payload)).expect_err("rejected");
        assert!(matches!(
            error,
            ExportCommandError::Invalid {
                code: "REQUEST_FINGERPRINT_MISMATCH",
                ..
            }
        ));
    }

    #[test]
    fn the_derived_fingerprint_is_accepted_when_claimed() {
        let root = TempDir::new("fingerprint-ok");
        let (approved, _source, _destination, mut payload) = fixture(&root);
        let request = export_request(&payload, None).expect("request");
        payload["requestFingerprint"] = json!(request.fingerprint());
        let ledger = ledger();

        let value = execute(&ledger, &service(&approved), &envelope(payload)).expect("export");
        assert_eq!(value["state"], "VERIFIED");
    }

    #[test]
    fn reconciling_an_unrecorded_export_is_a_typed_error() {
        let root = TempDir::new("reconcile");
        let (approved, _source, _destination, _payload) = fixture(&root);
        let reconcile = json!({
            "operation": "reconcile",
            "exportId": "never-exported",
        });
        let ledger = ledger();

        let error =
            execute(&ledger, &service(&approved), &envelope(reconcile)).expect_err("not recorded");

        assert!(matches!(
            error,
            ExportCommandError::Export(ExportError::ExportNotFound { .. })
        ));
        assert!(
            ledger
                .events_after("project", 0)
                .expect("events")
                .is_empty()
        );
    }

    #[test]
    fn an_unknown_operation_is_refused() {
        let root = TempDir::new("operation");
        let (approved, _source, _destination, mut payload) = fixture(&root);
        payload["operation"] = json!("copy");
        let ledger = ledger();

        let error =
            execute(&ledger, &service(&approved), &envelope(payload)).expect_err("rejected");

        assert!(matches!(
            error,
            ExportCommandError::Invalid {
                code: "INVALID_ARGS",
                ..
            }
        ));
    }

    #[test]
    fn an_unresolved_state_is_never_reported_as_success() {
        for state in ["UNKNOWN", "RECONCILING", "COPYING", "REQUESTED", "COPIED"] {
            let value = json!({ "state": state });
            assert_eq!(
                response_status(&value),
                nirman_ipc::UIResponseStatus::Accepted,
                "{state} must not be Completed"
            );
        }
        assert_eq!(
            response_status(&json!({ "state": "FAILED" })),
            nirman_ipc::UIResponseStatus::Failed
        );
        assert_eq!(
            response_status(&json!({ "state": "BLOCKED" })),
            nirman_ipc::UIResponseStatus::Rejected
        );
        assert_eq!(
            response_status(&json!({ "state": "BLOCKED", "approvalRequired": true })),
            nirman_ipc::UIResponseStatus::Accepted
        );
    }

    #[test]
    fn an_unknown_exporter_record_is_returned_unresolved() {
        let record = nirman_domain::ExportVerificationRecord {
            export_operation_state: "UNKNOWN".to_owned(),
            ..nirman_domain::ExportVerificationRecord::default()
        };
        let state = record_state(&record).expect("state");
        assert_eq!(state, ExportState::Unknown);
        assert!(!state.is_terminal());
        assert_eq!(event_type(state), "artifact.export.unresolved");
        let value = json!({ "state": state.as_str(), "resolved": state.is_terminal() });
        assert_eq!(value["resolved"], false);
        assert_ne!(
            response_status(&value),
            nirman_ipc::UIResponseStatus::Completed
        );
    }

    #[test]
    fn durable_records_round_trip_through_the_event_payload() {
        let record = ExportVerificationRecord {
            export_id: "export-1".to_owned(),
            artifact_id: "artifact-1".to_owned(),
            artifact_kind: "APK".to_owned(),
            byte_count: 7,
            destination_path_reference: r"C:\exports\out.apk".to_owned(),
            export_operation_state: "VERIFIED".to_owned(),
            idempotency_key: "key-1".to_owned(),
            request_fingerprint: "fingerprint-1".to_owned(),
            source_artifact_hash: "hash-1".to_owned(),
            ..ExportVerificationRecord::default()
        };
        let payload = json!({ "export": record_json(&record) });
        assert_eq!(record_from_event(&payload), Some(record));
        assert_eq!(record_from_event(&json!({})), None);
    }

    #[test]
    fn a_policy_decision_is_the_stricter_of_read_and_write() {
        let root = TempDir::new("policy-combine");
        let approved = root.path().join("approved");
        fs::create_dir_all(&approved).expect("approved");
        let source = root.path().join("app.apk");
        write_apk(&source, b"dex");
        let request = ExportRequest {
            export_id: "e".to_owned(),
            artifact_id: "a".to_owned(),
            artifact_kind: ArtifactKind::Apk,
            packaging_profile: PackagingProfile {
                profile_id: "p".to_owned(),
                required_artifacts: vec!["APK".to_owned()],
                ..PackagingProfile::default()
            },
            source_path: source,
            destination_path: approved.join("out.apk"),
            destination_kind: DestinationKind::LocalWindowsFilesystem,
            declared_source_hash: String::new(),
            source_revision: String::new(),
            checkpoint_id: String::new(),
            policy_decision_id: String::new(),
            signing_identity_binding_id: String::new(),
            validation_decision_id: String::new(),
            promotion_decision_id: String::new(),
            idempotency_key: "k".to_owned(),
            inspection: None,
        };
        assert_eq!(
            evaluate_export_policy(&approved, &request, RiskClass::ROUTINE).outcome,
            PolicyOutcome::Allow
        );
        assert_eq!(
            evaluate_export_policy(&approved, &request, RiskClass::PRIVILEGED).outcome,
            PolicyOutcome::Ask
        );
    }

    #[test]
    fn the_shadow_keeps_in_process_state_over_rehydrated_state() {
        let mut shadow = ExporterShadow::default();
        let fresh = ExportVerificationRecord {
            export_id: "export-1".to_owned(),
            export_operation_state: "VERIFIED".to_owned(),
            idempotency_key: "key".to_owned(),
            request_fingerprint: "fp".to_owned(),
            ..ExportVerificationRecord::default()
        };
        shadow.observe(&fresh);
        let stale = ExportVerificationRecord {
            export_id: "export-1".to_owned(),
            export_operation_state: "COPYING".to_owned(),
            idempotency_key: "key".to_owned(),
            request_fingerprint: "fp".to_owned(),
            ..ExportVerificationRecord::default()
        };
        shadow.absorb(vec![stale]);
        assert_eq!(
            shadow
                .records
                .get("export-1")
                .expect("record")
                .export_operation_state,
            "VERIFIED"
        );
    }

    #[test]
    fn a_verified_record_supersedes_its_unresolved_predecessor_after_a_restart() {
        let root = TempDir::new("shadow-latest");
        let approved = root.path().join("approved");
        fs::create_dir_all(&approved).expect("approved");
        let approved = fs::canonicalize(&approved).expect("canonical");
        let destination = approved.join("out.apk");
        let record = |state: &str| ExportVerificationRecord {
            export_id: "export-1".to_owned(),
            export_operation_state: state.to_owned(),
            idempotency_key: "key".to_owned(),
            request_fingerprint: "fp".to_owned(),
            destination_path_reference: destination.display().to_string(),
            ..ExportVerificationRecord::default()
        };

        // The events arrive oldest first. The unresolved record must not hide
        // the verified record that superseded it.
        let mut shadow = ExporterShadow::default();
        shadow.absorb(vec![record("UNKNOWN"), record("VERIFIED")]);
        assert_eq!(
            shadow
                .records
                .get("export-1")
                .expect("record")
                .export_operation_state,
            "VERIFIED"
        );

        // An older duplicate delivered later cannot downgrade it either.
        shadow.absorb(vec![record("COPYING")]);
        assert_eq!(
            shadow
                .records
                .get("export-1")
                .expect("record")
                .export_operation_state,
            "VERIFIED"
        );

        // With the prior attempt resolved, a new export to that destination is
        // not refused as an unresolved prior attempt.
        let request = ExportRequest {
            export_id: "export-2".to_owned(),
            artifact_id: "artifact-1".to_owned(),
            artifact_kind: ArtifactKind::Apk,
            packaging_profile: PackagingProfile {
                profile_id: "profile-1".to_owned(),
                required_artifacts: vec!["APK".to_owned()],
                ..PackagingProfile::default()
            },
            source_path: approved.join("source.apk"),
            destination_path: destination,
            destination_kind: DestinationKind::LocalWindowsFilesystem,
            declared_source_hash: String::new(),
            source_revision: String::new(),
            checkpoint_id: String::new(),
            policy_decision_id: String::new(),
            signing_identity_binding_id: String::new(),
            validation_decision_id: String::new(),
            promotion_decision_id: String::new(),
            idempotency_key: "new-key".to_owned(),
            inspection: None,
        };
        assert!(shadow.gate(&request, &approved).is_none());
    }

    #[test]
    fn the_export_command_is_registered_on_the_ledger_route() {
        let spec = resolve_command_kind("artifact.export").expect("registered");
        assert_eq!(spec.domain, nirman_ipc::TransactionDomain::Local);
    }

    #[test]
    fn an_export_event_carries_the_delivery_projection_flat() {
        let root = TempDir::new("delivery-projection");
        let (approved, _source, _destination, payload) = fixture(&root);
        let ledger = ledger();

        execute(&ledger, &service(&approved), &envelope(payload)).expect("export");

        let events = ledger.events_after("project", 0).expect("events");
        let event = events.last().expect("the export event");
        assert_eq!(event.event_type, "artifact.export.verified");
        // The delivery projection reads one export without unwrapping the
        // record: the state, the delivery kind, and the destination kind are
        // carried beside it and are the record's own values.
        assert_eq!(event.payload["state"], "VERIFIED");
        assert_eq!(event.payload["resolved"], json!(true));
        assert_eq!(event.payload["exportId"], "export-1");
        assert_eq!(event.payload["artifactId"], "artifact-1");
        assert_eq!(event.payload["exportOperationState"], "VERIFIED");
        assert_eq!(event.payload["deploymentDelivery"], "REQUIRED_APK");
        assert_eq!(
            event.payload["destinationKind"],
            event.payload["export"]["destinationKind"]
        );
        assert_eq!(event.payload["packagingProfileId"], "profile-1");
        assert_eq!(
            event.payload["sourceArtifactHash"],
            event.payload["export"]["sourceArtifactHash"]
        );
        assert_eq!(event.payload["export"]["exportId"], "export-1");
    }
}
