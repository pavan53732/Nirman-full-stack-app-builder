//! `MemoryStore`, `MemoryWriter`, and the canonical `MemoryRecord`
//! (TA §59.1, §59.5; BS §53.2).
//!
//! A model statement is never a memory write. A model-generated summary is
//! admitted only when it carries validated provenance with non-empty source
//! event ids; every project record must cite at least one source event. Memory
//! reads are project-scoped and never cross a project boundary.
//!
//! Runtime-improvement memory is a second, structurally separate store
//! (ADR-155). It spans projects only in anonymized form: an entry has no
//! project id, session id, path, revision, source-event id, or source-content
//! field, so it cannot be re-linked to the project that produced it, and a
//! project query can never reach it.

use std::collections::HashMap;

/// The canonical `class` of a memory record (BS §53.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum MemoryClass {
    /// A locked choice and its evidence.
    #[default]
    Decision,
    /// A rule the runtime must not violate later.
    Constraint,
    /// An observed property of the project or environment.
    Fact,
    /// A failed approach and its symptom signature.
    Failure,
    /// A produced file, build, or report reference.
    Artifact,
}

impl MemoryClass {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Decision => "DECISION",
            Self::Constraint => "CONSTRAINT",
            Self::Fact => "FACT",
            Self::Failure => "FAILURE",
            Self::Artifact => "ARTIFACT",
        }
    }
}

/// The canonical `scope` of a memory record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum MemoryScope {
    /// Visible only within one session.
    Session,
    /// Visible within one project.
    #[default]
    Project,
    /// Anonymized runtime-improvement memory.
    RuntimeImprovement,
}

impl MemoryScope {
    /// The canonical lowercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Project => "project",
            Self::RuntimeImprovement => "runtime_improvement",
        }
    }
}

/// The canonical `MemoryRecord` (nirman-schemas.md §2.50, owner TA §59.5).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MemoryRecord {
    /// `recordId` field of the canonical record.
    pub record_id: String,
    /// `projectId` field of the canonical record.
    pub project_id: String,
    /// `sessionId` field of the canonical record.
    pub session_id: String,
    /// `class` field of the canonical record.
    pub class: MemoryClass,
    /// `statement` field of the canonical record.
    pub statement: String,
    /// `sourceEventIds` field of the canonical record. Must be non-empty.
    pub source_event_ids: Vec<String>,
    /// `sourceRevision` field of the canonical record.
    pub source_revision: String,
    /// `confidence` field of the canonical record.
    pub confidence: f32,
    /// `scope` field of the canonical record.
    pub scope: MemoryScope,
    /// `retentionPolicy` field of the canonical record.
    pub retention_policy: String,
    /// `supersededBy` field of the canonical record.
    pub superseded_by: Option<String>,
    /// `createdAt` field of the canonical record.
    pub created_at: String,
}

impl MemoryRecord {
    /// Whether every canonical field is populated enough to persist.
    ///
    /// A canonical project memory record requires `recordId`, `projectId`,
    /// `sessionId`, `statement`, `sourceEventIds`, `sourceRevision`,
    /// `retentionPolicy`, and `createdAt`; `confidence` must be finite (NaN
    /// and infinities are rejected); and `scope` must be a canonical
    /// project-readable scope (`session` or `project`). The
    /// `runtime_improvement` scope belongs to the separate anonymized store
    /// and is never a complete project record (ADR-155, BS §53.9).
    pub fn is_complete(&self) -> bool {
        !self.record_id.trim().is_empty()
            && !self.project_id.trim().is_empty()
            && !self.session_id.trim().is_empty()
            && !self.statement.trim().is_empty()
            && !self.source_event_ids.is_empty()
            && !self.source_revision.trim().is_empty()
            && self.confidence.is_finite()
            && matches!(self.scope, MemoryScope::Session | MemoryScope::Project)
            && !self.retention_policy.trim().is_empty()
            && !self.created_at.trim().is_empty()
    }
}

/// Where a memory write came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MemoryOrigin {
    /// A validated runtime event.
    #[default]
    ValidatedEvent,
    /// An approved decision node.
    ApprovedDecision,
    /// A user confirmation.
    UserConfirmation,
    /// A model-generated summary.
    ModelSummary,
}

impl MemoryOrigin {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ValidatedEvent => "VALIDATED_EVENT",
            Self::ApprovedDecision => "APPROVED_DECISION",
            Self::UserConfirmation => "USER_CONFIRMATION",
            Self::ModelSummary => "MODEL_SUMMARY",
        }
    }
}

/// Provenance attached to a memory write.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MemoryProvenance {
    /// What produced the record.
    pub origin: MemoryOrigin,
    /// The source events that were validated for this record.
    pub source_event_ids: Vec<String>,
    /// Whether the provenance was validated by the runtime.
    pub validated: bool,
}

impl MemoryProvenance {
    /// Validated provenance from runtime events.
    pub fn validated(origin: MemoryOrigin, source_event_ids: Vec<String>) -> Self {
        Self {
            origin,
            source_event_ids,
            validated: true,
        }
    }

    /// Unvalidated model-generated provenance.
    pub fn model_summary() -> Self {
        Self {
            origin: MemoryOrigin::ModelSummary,
            source_event_ids: Vec::new(),
            validated: false,
        }
    }
}

/// A proposed memory write.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MemoryProposal {
    /// The record to persist.
    pub record: MemoryRecord,
    /// Where the write came from.
    pub provenance: MemoryProvenance,
}

/// Why a memory read or write was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MemoryError {
    /// The record cites no source event (TA §59.5).
    #[default]
    MissingSourceEvent,
    /// A model-generated summary lacks validated provenance.
    UnvalidatedModelMemory,
    /// The record has no project scope.
    MissingProjectScope,
    /// A required canonical field is empty.
    IncompleteRecord,
    /// A runtime-improvement entry carried project, path, source, or
    /// re-linking data, or a canonical project record claimed the
    /// runtime-improvement scope.
    ScopeViolation,
    /// A read crossed between project-scoped memory and the
    /// runtime-improvement store.
    CrossStoreRead,
}

impl MemoryError {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingSourceEvent => "MISSING_SOURCE_EVENT",
            Self::UnvalidatedModelMemory => "UNVALIDATED_MODEL_MEMORY",
            Self::MissingProjectScope => "MISSING_PROJECT_SCOPE",
            Self::IncompleteRecord => "INCOMPLETE_RECORD",
            Self::ScopeViolation => "SCOPE_VIOLATION",
            Self::CrossStoreRead => "CROSS_STORE_READ",
        }
    }
}

impl std::fmt::Display for MemoryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::error::Error for MemoryError {}

/// A project-scoped memory query.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MemoryQuery {
    /// The project scope. A query never returns another project's records.
    pub project_id: String,
    /// Optional scope filter. `RuntimeImprovement` is refused with
    /// `MemoryError::CrossStoreRead`: that memory has its own store.
    pub scope: Option<MemoryScope>,
    /// Optional class filter.
    pub class: Option<MemoryClass>,
}

/// One anonymized runtime-improvement memory entry (ADR-155).
///
/// This type is the whole stored row. It has no project id, session id, path,
/// revision, source-event id, or source-content field, so an entry cannot be
/// re-linked to the project that produced it. The class, the abstract signal,
/// and the retention policy are the only transferable facts.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct RuntimeImprovementEntry {
    /// The class of the abstract signal.
    pub class: MemoryClass,
    /// The abstract failure or compatibility signal.
    pub signal: String,
    /// The retention policy for the anonymized entry.
    pub retention_policy: String,
}

/// A runtime-improvement memory query.
///
/// The store is never project-addressable. [`RuntimeImprovementQuery::for_project`]
/// exists only so that an attempted cross-store read is expressible, and the
/// store refuses it with [`MemoryError::CrossStoreRead`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RuntimeImprovementQuery {
    /// Optional class filter.
    pub class: Option<MemoryClass>,
    /// A project selector. No non-empty value is ever accepted.
    pub project_id: Option<String>,
}

impl RuntimeImprovementQuery {
    /// A query that attempts to read runtime-improvement memory for one
    /// project. The store refuses it (ADR-155).
    pub fn for_project(project_id: impl Into<String>) -> Self {
        Self {
            class: None,
            project_id: Some(project_id.into()),
        }
    }
}

/// Read side of the memory boundary.
pub trait MemoryStore {
    /// Query records in one project.
    fn query(&self, query: &MemoryQuery) -> Result<Vec<MemoryRecord>, MemoryError>;
}

/// Read side of the runtime-improvement memory boundary.
pub trait RuntimeImprovementStore {
    /// Query the anonymized runtime-improvement entries.
    fn query_runtime_improvements(
        &self,
        query: &RuntimeImprovementQuery,
    ) -> Result<Vec<RuntimeImprovementEntry>, MemoryError>;
}

/// The outcome of a scope-routed memory write.
#[derive(Debug, Clone, PartialEq)]
pub enum MemoryWriteOutcome {
    /// Admitted to project-scoped memory.
    Project(MemoryRecord),
    /// Admitted to the separate anonymized runtime-improvement store.
    RuntimeImprovement(RuntimeImprovementEntry),
}

/// Write side of the memory boundary.
pub trait MemoryWriter {
    /// Admit one memory write to the store its scope names, or refuse it.
    fn write(&mut self, proposal: MemoryProposal) -> Result<MemoryWriteOutcome, MemoryError>;
}

/// Validate a project-scoped memory write before it becomes memory.
///
/// * A runtime-improvement record is refused: it is not a canonical
///   project-scoped record and belongs to the separate store (ADR-155).
/// * A record with no source event is refused (TA §59.5).
/// * A model-generated summary is refused without validated provenance and
///   validated source events.
pub fn admit_memory(proposal: &MemoryProposal) -> Result<(), MemoryError> {
    let record = &proposal.record;
    if record.scope == MemoryScope::RuntimeImprovement {
        return Err(MemoryError::ScopeViolation);
    }
    if record.source_event_ids.is_empty() {
        return Err(MemoryError::MissingSourceEvent);
    }
    if record.project_id.trim().is_empty() {
        return Err(MemoryError::MissingProjectScope);
    }
    if !record.is_complete() {
        return Err(MemoryError::IncompleteRecord);
    }
    if proposal.provenance.origin == MemoryOrigin::ModelSummary
        && (!proposal.provenance.validated || proposal.provenance.source_event_ids.is_empty())
    {
        return Err(MemoryError::UnvalidatedModelMemory);
    }
    Ok(())
}

/// An in-memory `MemoryStore` + `MemoryWriter` with two separate stores:
/// project-scoped records, and anonymized runtime-improvement entries.
///
/// This is the boundary implementation used by tests and by callers that do
/// not own the durable ledger; the runtime's durable implementation lives with
/// the control plane.
#[derive(Debug, Clone, Default)]
pub struct InMemoryMemoryStore {
    records: HashMap<String, Vec<MemoryRecord>>,
    runtime_improvements: Vec<RuntimeImprovementEntry>,
}

impl InMemoryMemoryStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Every project, session, record, and source-event identifier this store
    /// has seen. A runtime-improvement signal may contain none of them.
    fn known_identifiers(&self) -> Vec<&str> {
        let mut identifiers = Vec::new();
        for (project_id, records) in &self.records {
            identifiers.push(project_id.as_str());
            for record in records {
                identifiers.push(record.record_id.as_str());
                identifiers.push(record.session_id.as_str());
                identifiers.extend(record.source_event_ids.iter().map(String::as_str));
            }
        }
        identifiers.retain(|identifier| !identifier.trim().is_empty());
        identifiers
    }

    /// Every project statement this store holds, used to refuse a verbatim
    /// copy of project content as a runtime-improvement signal.
    fn project_statements(&self) -> impl Iterator<Item = &str> + '_ {
        self.records
            .values()
            .flatten()
            .map(|record| record.statement.as_str())
    }

    /// Whether `text` is safe to store in the anonymized runtime-improvement
    /// store: one line, no path, no known project identifier, and not a
    /// verbatim copy of project content (ADR-155, BS §53.9).
    fn is_anonymized(&self, text: &str) -> bool {
        // Source content is multi-line by nature; an abstract signal is one line.
        if text.contains('\n') || text.contains('\r') {
            return false;
        }
        if contains_path(text) {
            return false;
        }
        if self
            .known_identifiers()
            .iter()
            .any(|identifier| contains_identifier(text, identifier))
        {
            return false;
        }
        !self
            .project_statements()
            .any(|statement| statement.trim() == text)
    }

    /// Admit one runtime-improvement write as an anonymized entry, or refuse
    /// it when it carries anything that could re-link to a project.
    fn admit_runtime_improvement(
        &self,
        proposal: &MemoryProposal,
    ) -> Result<RuntimeImprovementEntry, MemoryError> {
        let record = &proposal.record;
        if record.scope != MemoryScope::RuntimeImprovement {
            return Err(MemoryError::ScopeViolation);
        }
        // A runtime-improvement entry is not a project record: every
        // project-identifying field must be absent.
        if !record.project_id.trim().is_empty()
            || !record.session_id.trim().is_empty()
            || !record.record_id.trim().is_empty()
            || !record.source_revision.trim().is_empty()
            || !record.source_event_ids.is_empty()
            || record.superseded_by.is_some()
        {
            return Err(MemoryError::ScopeViolation);
        }
        if proposal.provenance.origin == MemoryOrigin::ModelSummary
            && (!proposal.provenance.validated || proposal.provenance.source_event_ids.is_empty())
        {
            return Err(MemoryError::UnvalidatedModelMemory);
        }
        let signal = record.statement.trim();
        let retention_policy = record.retention_policy.trim();
        if signal.is_empty() || retention_policy.is_empty() {
            return Err(MemoryError::IncompleteRecord);
        }
        // Every stored column is anonymized, not just the signal: a path or
        // identifier in the retention policy re-links the entry just as well.
        if !self.is_anonymized(signal) || !self.is_anonymized(retention_policy) {
            return Err(MemoryError::ScopeViolation);
        }
        Ok(RuntimeImprovementEntry {
            class: record.class,
            signal: signal.to_string(),
            retention_policy: retention_policy.to_string(),
        })
    }
}

impl MemoryStore for InMemoryMemoryStore {
    fn query(&self, query: &MemoryQuery) -> Result<Vec<MemoryRecord>, MemoryError> {
        if query.project_id.trim().is_empty() {
            return Err(MemoryError::MissingProjectScope);
        }
        if query.scope == Some(MemoryScope::RuntimeImprovement) {
            return Err(MemoryError::CrossStoreRead);
        }
        let records = self
            .records
            .get(&query.project_id)
            .cloned()
            .unwrap_or_default();
        Ok(records
            .into_iter()
            .filter(|record| query.scope.is_none_or(|scope| record.scope == scope))
            .filter(|record| query.class.is_none_or(|class| record.class == class))
            .collect())
    }
}

impl RuntimeImprovementStore for InMemoryMemoryStore {
    fn query_runtime_improvements(
        &self,
        query: &RuntimeImprovementQuery,
    ) -> Result<Vec<RuntimeImprovementEntry>, MemoryError> {
        if query
            .project_id
            .as_deref()
            .is_some_and(|project_id| !project_id.trim().is_empty())
        {
            return Err(MemoryError::CrossStoreRead);
        }
        Ok(self
            .runtime_improvements
            .iter()
            .filter(|entry| query.class.is_none_or(|class| entry.class == class))
            .cloned()
            .collect())
    }
}

impl MemoryWriter for InMemoryMemoryStore {
    fn write(&mut self, proposal: MemoryProposal) -> Result<MemoryWriteOutcome, MemoryError> {
        if proposal.record.scope == MemoryScope::RuntimeImprovement {
            let entry = self.admit_runtime_improvement(&proposal)?;
            if !self.runtime_improvements.contains(&entry) {
                self.runtime_improvements.push(entry.clone());
            }
            return Ok(MemoryWriteOutcome::RuntimeImprovement(entry));
        }
        admit_memory(&proposal)?;
        let record = proposal.record;
        self.records
            .entry(record.project_id.clone())
            .or_default()
            .push(record.clone());
        Ok(MemoryWriteOutcome::Project(record))
    }
}

/// Whether `text` looks like it names a filesystem path or URL.
fn contains_path(text: &str) -> bool {
    if text.contains('\\') || text.contains("://") {
        return true;
    }
    let bytes = text.as_bytes();
    if bytes
        .windows(3)
        .any(|window| window[0].is_ascii_alphabetic() && window[1] == b':' && window[2] == b'/')
    {
        return true;
    }
    text.split_whitespace().any(|token| {
        let token = token.trim_matches(|c: char| {
            !(c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '~'))
        });
        token.contains('/')
            && (token.starts_with('/')
                || token.starts_with('~')
                || token.contains("../")
                || token.split('/').any(|segment| {
                    segment.contains('.')
                        && !segment.chars().all(|c| c.is_ascii_digit() || c == '.')
                }))
    })
}

/// Whether `text` contains `identifier` as a whole token.
fn contains_identifier(text: &str, identifier: &str) -> bool {
    let identifier = identifier.trim();
    if identifier.is_empty() {
        return false;
    }
    text.match_indices(identifier).any(|(start, _)| {
        let end = start + identifier.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        !before.is_some_and(is_identifier_char) && !after.is_some_and(is_identifier_char)
    })
}

/// Whether `c` can be part of an identifier.
fn is_identifier_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(project: &str, events: Vec<String>) -> MemoryRecord {
        MemoryRecord {
            record_id: "m1".into(),
            project_id: project.into(),
            session_id: "s1".into(),
            class: MemoryClass::Fact,
            statement: "the build succeeded".into(),
            source_event_ids: events,
            source_revision: "r1".into(),
            confidence: 0.9,
            scope: MemoryScope::Project,
            retention_policy: "project".into(),
            superseded_by: None,
            created_at: "t0".into(),
        }
    }

    fn runtime_record(signal: &str) -> MemoryProposal {
        MemoryProposal {
            record: MemoryRecord {
                record_id: String::new(),
                project_id: String::new(),
                session_id: String::new(),
                class: MemoryClass::Failure,
                statement: signal.into(),
                source_event_ids: Vec::new(),
                source_revision: String::new(),
                confidence: 0.8,
                scope: MemoryScope::RuntimeImprovement,
                retention_policy: "runtime_improvement".into(),
                superseded_by: None,
                created_at: "t0".into(),
            },
            provenance: MemoryProvenance::validated(
                MemoryOrigin::ValidatedEvent,
                vec!["e1".into()],
            ),
        }
    }

    fn project_proposal(project: &str) -> MemoryProposal {
        MemoryProposal {
            record: record(project, vec!["e1".into()]),
            provenance: MemoryProvenance::validated(
                MemoryOrigin::ValidatedEvent,
                vec!["e1".into()],
            ),
        }
    }

    #[test]
    fn memory_write_without_source_event_is_rejected() {
        let mut store = InMemoryMemoryStore::new();
        let proposal = MemoryProposal {
            record: record("p1", Vec::new()),
            provenance: MemoryProvenance::validated(
                MemoryOrigin::ValidatedEvent,
                vec!["e1".into()],
            ),
        };
        assert_eq!(store.write(proposal), Err(MemoryError::MissingSourceEvent));
    }

    #[test]
    fn model_summary_without_validated_provenance_is_rejected() {
        let mut store = InMemoryMemoryStore::new();
        let proposal = MemoryProposal {
            record: record("p1", vec!["e1".into()]),
            provenance: MemoryProvenance::model_summary(),
        };
        assert_eq!(
            store.write(proposal),
            Err(MemoryError::UnvalidatedModelMemory)
        );
    }

    #[test]
    fn validated_model_summary_is_admitted() {
        let mut store = InMemoryMemoryStore::new();
        let proposal = MemoryProposal {
            record: record("p1", vec!["e1".into()]),
            provenance: MemoryProvenance::validated(MemoryOrigin::ModelSummary, vec!["e1".into()]),
        };
        assert!(store.write(proposal).is_ok());
    }

    #[test]
    fn validated_model_summary_with_empty_source_events_is_refused() {
        let mut store = InMemoryMemoryStore::new();
        let proposal = MemoryProposal {
            record: record("p1", vec!["e1".into()]),
            provenance: MemoryProvenance {
                origin: MemoryOrigin::ModelSummary,
                source_event_ids: Vec::new(),
                validated: true,
            },
        };
        assert_eq!(
            store.write(proposal),
            Err(MemoryError::UnvalidatedModelMemory)
        );
    }

    #[test]
    fn unvalidated_model_summary_with_source_events_is_refused() {
        let mut store = InMemoryMemoryStore::new();
        let proposal = MemoryProposal {
            record: record("p1", vec!["e1".into()]),
            provenance: MemoryProvenance {
                origin: MemoryOrigin::ModelSummary,
                source_event_ids: vec!["e1".into()],
                validated: false,
            },
        };
        assert_eq!(
            store.write(proposal),
            Err(MemoryError::UnvalidatedModelMemory)
        );
    }

    #[test]
    fn memory_record_completeness_enforces_every_canonical_field() {
        let complete = record("p1", vec!["e1".into()]);
        assert!(complete.is_complete());

        let mut missing_session = complete.clone();
        missing_session.session_id.clear();
        assert!(!missing_session.is_complete());

        let mut missing_retention = complete.clone();
        missing_retention.retention_policy.clear();
        assert!(!missing_retention.is_complete());

        let mut whitespace_retention = complete.clone();
        whitespace_retention.retention_policy = "   ".into();
        assert!(!whitespace_retention.is_complete());

        let mut missing_created = complete.clone();
        missing_created.created_at.clear();
        assert!(!missing_created.is_complete());

        let mut runtime_scope = complete.clone();
        runtime_scope.scope = MemoryScope::RuntimeImprovement;
        assert!(!runtime_scope.is_complete());

        let mut session_scope = complete.clone();
        session_scope.scope = MemoryScope::Session;
        assert!(session_scope.is_complete());

        for confidence in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut invalid_confidence = complete.clone();
            invalid_confidence.confidence = confidence;
            assert!(
                !invalid_confidence.is_complete(),
                "confidence {confidence} must be rejected"
            );
        }

        let mut missing_event = complete;
        missing_event.source_event_ids.clear();
        assert!(!missing_event.is_complete());
    }

    #[test]
    fn queries_never_cross_project_boundaries() {
        let mut store = InMemoryMemoryStore::new();
        for (project, id) in [("p1", "a"), ("p2", "b")] {
            let mut rec = record(project, vec!["e1".into()]);
            rec.record_id = id.into();
            store
                .write(MemoryProposal {
                    record: rec,
                    provenance: MemoryProvenance::validated(
                        MemoryOrigin::ValidatedEvent,
                        vec!["e1".into()],
                    ),
                })
                .unwrap();
        }
        let result = store
            .query(&MemoryQuery {
                project_id: "p1".into(),
                ..MemoryQuery::default()
            })
            .unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].record_id, "a");
    }

    #[test]
    fn empty_project_query_is_refused() {
        let store = InMemoryMemoryStore::new();
        assert_eq!(
            store.query(&MemoryQuery::default()),
            Err(MemoryError::MissingProjectScope)
        );
    }

    #[test]
    fn canonical_admission_refuses_runtime_improvement_scope() {
        let proposal = MemoryProposal {
            record: MemoryRecord {
                scope: MemoryScope::RuntimeImprovement,
                ..record("p1", vec!["e1".into()])
            },
            provenance: MemoryProvenance::validated(
                MemoryOrigin::ValidatedEvent,
                vec!["e1".into()],
            ),
        };
        assert_eq!(admit_memory(&proposal), Err(MemoryError::ScopeViolation));
    }

    #[test]
    fn runtime_improvement_entries_carry_no_project_data() {
        let mut store = InMemoryMemoryStore::new();
        store.write(project_proposal("p1")).unwrap();
        let outcome = store
            .write(runtime_record("gradle sync fails after an offline cache"))
            .unwrap();
        let MemoryWriteOutcome::RuntimeImprovement(entry) = outcome else {
            panic!("runtime-improvement write must reach the runtime store");
        };
        assert_eq!(entry.class, MemoryClass::Failure);
        assert_eq!(entry.signal, "gradle sync fails after an offline cache");
        assert_eq!(entry.retention_policy, "runtime_improvement");
        assert!(!entry.signal.contains("p1"));
        assert_eq!(
            store
                .query_runtime_improvements(&RuntimeImprovementQuery::default())
                .unwrap(),
            vec![entry]
        );
    }

    #[test]
    fn runtime_improvement_memory_is_not_reachable_through_a_project_query() {
        let mut store = InMemoryMemoryStore::new();
        store.write(project_proposal("p1")).unwrap();
        store
            .write(runtime_record("emulator boot timeout is retryable"))
            .unwrap();
        let project = store
            .query(&MemoryQuery {
                project_id: "p1".into(),
                ..MemoryQuery::default()
            })
            .unwrap();
        assert_eq!(project.len(), 1);
        assert_eq!(project[0].record_id, "m1");
        assert_eq!(
            store.query(&MemoryQuery {
                project_id: "p1".into(),
                scope: Some(MemoryScope::RuntimeImprovement),
                ..MemoryQuery::default()
            }),
            Err(MemoryError::CrossStoreRead)
        );
        assert_eq!(
            store.query_runtime_improvements(&RuntimeImprovementQuery::for_project("p1")),
            Err(MemoryError::CrossStoreRead)
        );
    }

    #[test]
    fn runtime_improvement_writes_with_project_data_are_refused() {
        let mut store = InMemoryMemoryStore::new();
        store.write(project_proposal("p1")).unwrap();

        let mut proposal = runtime_record("gradle sync fails");
        proposal.record.project_id = "p1".into();
        assert_eq!(store.write(proposal), Err(MemoryError::ScopeViolation));

        let mut proposal = runtime_record("gradle sync fails");
        proposal.record.session_id = "s1".into();
        assert_eq!(store.write(proposal), Err(MemoryError::ScopeViolation));

        let mut proposal = runtime_record("gradle sync fails");
        proposal.record.record_id = "m1".into();
        assert_eq!(store.write(proposal), Err(MemoryError::ScopeViolation));

        let mut proposal = runtime_record("gradle sync fails");
        proposal.record.source_event_ids = vec!["e1".into()];
        assert_eq!(store.write(proposal), Err(MemoryError::ScopeViolation));

        let mut proposal = runtime_record("gradle sync fails");
        proposal.record.source_revision = "r1".into();
        assert_eq!(store.write(proposal), Err(MemoryError::ScopeViolation));

        assert_eq!(
            store.write(runtime_record("failed to read C:/work/app/build.gradle")),
            Err(MemoryError::ScopeViolation)
        );
        assert_eq!(
            store.write(runtime_record("p1 leaks into the transfer")),
            Err(MemoryError::ScopeViolation)
        );
        assert_eq!(
            store.write(runtime_record("the build succeeded")),
            Err(MemoryError::ScopeViolation)
        );
        assert_eq!(
            store.write(runtime_record("first line\nsecond line")),
            Err(MemoryError::ScopeViolation)
        );
        assert!(
            store
                .query_runtime_improvements(&RuntimeImprovementQuery::default())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn runtime_improvement_retention_policy_is_anonymized_too() {
        let mut store = InMemoryMemoryStore::new();
        store.write(project_proposal("p1")).unwrap();

        let mut proposal = runtime_record("offline cache outlives the sync");
        proposal.record.retention_policy = "C:/work/app/retention".into();
        assert_eq!(store.write(proposal), Err(MemoryError::ScopeViolation));

        let mut proposal = runtime_record("offline cache outlives the sync");
        proposal.record.retention_policy = "keep p1 forever".into();
        assert_eq!(store.write(proposal), Err(MemoryError::ScopeViolation));

        let mut proposal = runtime_record("offline cache outlives the sync");
        proposal.record.retention_policy = "the build succeeded".into();
        assert_eq!(store.write(proposal), Err(MemoryError::ScopeViolation));

        assert!(
            store
                .query_runtime_improvements(&RuntimeImprovementQuery::default())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn runtime_improvement_write_keeps_model_provenance_rule() {
        let mut store = InMemoryMemoryStore::new();
        let mut proposal = runtime_record("offline cache outlives the sync");
        proposal.provenance = MemoryProvenance::model_summary();
        assert_eq!(
            store.write(proposal),
            Err(MemoryError::UnvalidatedModelMemory)
        );
        let mut proposal = runtime_record("offline cache outlives the sync");
        proposal.provenance =
            MemoryProvenance::validated(MemoryOrigin::ModelSummary, vec!["e1".into()]);
        assert!(store.write(proposal).is_ok());
    }

    #[test]
    fn runtime_improvement_writes_are_deduplicated() {
        let mut store = InMemoryMemoryStore::new();
        store.write(runtime_record("same abstract signal")).unwrap();
        store.write(runtime_record("same abstract signal")).unwrap();
        assert_eq!(
            store
                .query_runtime_improvements(&RuntimeImprovementQuery::default())
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn project_memory_is_unchanged_by_runtime_writes() {
        let mut store = InMemoryMemoryStore::new();
        store.write(project_proposal("p1")).unwrap();
        store
            .write(runtime_record("emulator boot timeout is retryable"))
            .unwrap();
        let result = store
            .query(&MemoryQuery {
                project_id: "p1".into(),
                ..MemoryQuery::default()
            })
            .unwrap();
        assert_eq!(result, vec![record("p1", vec!["e1".into()])]);
    }
}
