//! The evidence dependency graph and completion-support query.
//!
//! The graph is the in-memory `EvidenceAuthority` relation: records are
//! immutable data, and only this structure assigns freshness, propagates
//! invalidation, and answers whether a record may support completion.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::error::Error;
use std::fmt;

use nirman_domain::ids::EvidenceId;

use crate::dependency::{
    DependencyType, EvidenceDependency, EvidenceDependencyId, InvalidationReason,
};
use crate::record::{
    EvidenceCaptureError, EvidenceFreshness, EvidenceProvenance, EvidenceRecord, EvidenceResult,
    EvidenceSubject, EvidenceType, ReproducibilityStatus,
};

type DependencyKey = (DependencyType, String);

/// The authority-maintained state of one evidence record.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordState {
    freshness: EvidenceFreshness,
    reason: Option<InvalidationReason>,
}

/// Rejection of an operation that would corrupt the dependency relation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvidenceGraphError {
    /// A record with this id already exists.
    DuplicateEvidence(EvidenceId),
    /// A dependency with this id already exists.
    DuplicateDependency(EvidenceDependencyId),
    /// A record references a dependency id that is not registered.
    UnknownDependency(EvidenceDependencyId),
    /// A dependency names a different evidence record than the one listing it.
    DependencyEvidenceMismatch {
        /// The dependency record.
        dependency_id: EvidenceDependencyId,
        /// The record that listed the dependency.
        expected: EvidenceId,
        /// The record the dependency actually belongs to.
        actual: EvidenceId,
    },
    /// A record failed capture validation.
    InvalidCapture(EvidenceCaptureError),
    /// A subject-bearing observation is missing an observation subject that
    /// TA §23.3 requires of its evidence type.
    MissingObservationSubject {
        /// The record.
        evidence_id: EvidenceId,
        /// The evidence type that requires the subject.
        evidence_type: EvidenceType,
        /// The missing canonical field.
        subject: EvidenceSubject,
    },
    /// The record already carries a `supersededBy` value.
    RecordAlreadySuperseded {
        /// The record.
        evidence_id: EvidenceId,
        /// The record that supersedes it.
        superseded_by: EvidenceId,
    },
    /// The record named by `supersedes` does not exist.
    UnknownSupersession(EvidenceId),
    /// The record named by `supersedes` is already superseded.
    SupersessionTargetAlreadySuperseded {
        /// The already superseded record.
        evidence_id: EvidenceId,
        /// The record that supersedes it.
        superseded_by: EvidenceId,
    },
    /// A record cannot supersede itself.
    SelfSupersession(EvidenceId),
    /// An evidence-to-evidence dependency cannot point at itself.
    SelfEvidenceDependency(EvidenceId),
    /// An evidence-to-evidence dependency would close a cycle.
    EvidenceDependencyCycle {
        /// The prerequisite that would gain a dependent.
        prerequisite: EvidenceId,
        /// The dependent that already reaches the prerequisite.
        dependent: EvidenceId,
    },
    /// One endpoint of an evidence-to-evidence dependency is unknown.
    UnknownEvidence(EvidenceId),
}

impl fmt::Display for EvidenceGraphError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateEvidence(evidence_id) => {
                write!(formatter, "evidence {evidence_id} already exists")
            }
            Self::DuplicateDependency(dependency_id) => {
                write!(formatter, "dependency {dependency_id} already exists")
            }
            Self::UnknownDependency(dependency_id) => {
                write!(formatter, "dependency {dependency_id} is not registered")
            }
            Self::DependencyEvidenceMismatch {
                dependency_id,
                expected,
                actual,
            } => write!(
                formatter,
                "dependency {dependency_id} belongs to {actual}, not to {expected}"
            ),
            Self::InvalidCapture(error) => write!(formatter, "invalid evidence capture: {error}"),
            Self::MissingObservationSubject {
                evidence_id,
                evidence_type,
                subject,
            } => write!(
                formatter,
                "evidence {evidence_id} of type {evidence_type} is missing its required observation subject {subject}"
            ),
            Self::RecordAlreadySuperseded {
                evidence_id,
                superseded_by,
            } => write!(
                formatter,
                "evidence {evidence_id} is already superseded by {superseded_by}"
            ),
            Self::UnknownSupersession(evidence_id) => {
                write!(
                    formatter,
                    "supersession target {evidence_id} does not exist"
                )
            }
            Self::SupersessionTargetAlreadySuperseded {
                evidence_id,
                superseded_by,
            } => write!(
                formatter,
                "supersession target {evidence_id} is already superseded by {superseded_by}"
            ),
            Self::SelfSupersession(evidence_id) => {
                write!(formatter, "evidence {evidence_id} cannot supersede itself")
            }
            Self::SelfEvidenceDependency(evidence_id) => {
                write!(formatter, "evidence {evidence_id} cannot depend on itself")
            }
            Self::EvidenceDependencyCycle {
                prerequisite,
                dependent,
            } => write!(
                formatter,
                "dependency {dependent} -> {prerequisite} would close a cycle"
            ),
            Self::UnknownEvidence(evidence_id) => {
                write!(formatter, "evidence {evidence_id} does not exist")
            }
        }
    }
}

impl Error for EvidenceGraphError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidCapture(error) => Some(error),
            _ => None,
        }
    }
}

/// What an invalidation started from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvalidationRoot {
    /// One dependency identity changed.
    Dependency {
        /// The dependency type.
        dependency_type: DependencyType,
        /// The identity that changed.
        dependency_identity: String,
        /// The dependency records that were retired.
        dependency_ids: BTreeSet<EvidenceDependencyId>,
    },
    /// One evidence record was explicitly invalidated.
    Evidence(EvidenceId),
}

/// The deterministic result of one invalidation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidationOutcome {
    /// What the invalidation started from.
    pub root: InvalidationRoot,
    /// Every evidence record newly marked `Stale` or `Invalidated`, sorted.
    pub invalidated: BTreeSet<EvidenceId>,
    /// The reason recorded on every affected record.
    pub reason: InvalidationReason,
}

/// Why a record may not support completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionRefusalKind {
    /// The record is unknown to the authority.
    UnknownEvidence,
    /// A dependency changed after the record was produced.
    Stale {
        /// The recorded reason, when one exists.
        reason: Option<InvalidationReason>,
    },
    /// The record was deterministically invalidated.
    Invalidated {
        /// The recorded reason, when one exists.
        reason: Option<InvalidationReason>,
    },
    /// A newer record supersedes this one.
    Superseded {
        /// The record that supersedes it.
        superseded_by: EvidenceId,
    },
    /// The record's result is not `PASSED` (implementation detail: the
    /// canonical schema has no refusal vocabulary, so the kind is local).
    NonPassingResult {
        /// The recorded result.
        result: EvidenceResult,
    },
    /// The record is marked `NOT_REPRODUCIBLE` (implementation detail).
    NotReproducible,
    /// A model or worker asserted the record without an observation.
    ModelAuthored {
        /// The recorded provenance class.
        provenance: EvidenceProvenance,
    },
}

/// A typed refusal to let one record support completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionRefusal {
    /// The record that was queried.
    pub evidence_id: EvidenceId,
    /// Why it cannot support completion.
    pub kind: CompletionRefusalKind,
}

impl fmt::Display for CompletionRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            CompletionRefusalKind::UnknownEvidence => {
                write!(formatter, "evidence {} is unknown", self.evidence_id)
            }
            CompletionRefusalKind::Stale { reason } => {
                write!(formatter, "evidence {} is stale", self.evidence_id)?;
                write_reason(formatter, reason.as_ref())
            }
            CompletionRefusalKind::Invalidated { reason } => {
                write!(formatter, "evidence {} is invalidated", self.evidence_id)?;
                write_reason(formatter, reason.as_ref())
            }
            CompletionRefusalKind::Superseded { superseded_by } => write!(
                formatter,
                "evidence {} is superseded by {superseded_by}",
                self.evidence_id
            ),
            CompletionRefusalKind::NonPassingResult { result } => write!(
                formatter,
                "evidence {} recorded a non-passing result ({result})",
                self.evidence_id
            ),
            CompletionRefusalKind::NotReproducible => write!(
                formatter,
                "evidence {} is marked not reproducible",
                self.evidence_id
            ),
            CompletionRefusalKind::ModelAuthored { provenance } => write!(
                formatter,
                "evidence {} is {provenance}, not an observation",
                self.evidence_id
            ),
        }
    }
}

fn write_reason(
    formatter: &mut fmt::Formatter<'_>,
    reason: Option<&InvalidationReason>,
) -> fmt::Result {
    match reason {
        Some(reason) => write!(formatter, ": {reason}"),
        None => Ok(()),
    }
}

/// The answer to the completion-support query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionSupport<'a> {
    /// The record is current and not superseded.
    Supported {
        /// The record that may support completion.
        record: &'a EvidenceRecord,
    },
    /// The record may not support completion.
    Refused {
        /// The typed refusal.
        refusal: CompletionRefusal,
    },
}

impl<'a> CompletionSupport<'a> {
    /// Whether the record supports completion.
    pub fn is_supported(&self) -> bool {
        matches!(self, Self::Supported { .. })
    }

    /// The supporting record, when there is one.
    pub fn record(&self) -> Option<&'a EvidenceRecord> {
        match self {
            Self::Supported { record } => Some(record),
            Self::Refused { .. } => None,
        }
    }
}

/// The answer to the completion-support query over a required evidence set.
///
/// A set is supported only when it is non-empty and every record in it
/// supports completion on its own. An empty requirement set is never
/// supported: a completion claim must cite at least one requirement, and a
/// model summary can never be one of them because a summary record is refused
/// by [`CompletionRefusalKind::ModelAuthored`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionSupportSummary {
    /// Every distinct evidence id that was queried, sorted.
    pub queried: BTreeSet<EvidenceId>,
    /// One refusal per unsupported id, in the query order.
    pub refusals: Vec<CompletionRefusal>,
}

impl CompletionSupportSummary {
    /// Whether every required record supports completion.
    pub fn is_supported(&self) -> bool {
        !self.queried.is_empty() && self.refusals.is_empty()
    }

    /// The ids that were refused, in the query order.
    pub fn refused_ids(&self) -> impl Iterator<Item = &EvidenceId> {
        self.refusals.iter().map(|refusal| &refusal.evidence_id)
    }
}

/// The evidence dependency graph.
///
/// Records are inserted once and never mutated by the graph except for the
/// authority-written `supersededBy` and `invalidationReason` fields. All
/// traversal uses ordered maps and sets, so the same inputs always produce
/// the same invalidation outcome.
#[derive(Debug, Clone, Default)]
pub struct EvidenceGraph {
    records: BTreeMap<EvidenceId, EvidenceRecord>,
    dependencies: BTreeMap<EvidenceDependencyId, EvidenceDependency>,
    states: BTreeMap<EvidenceId, RecordState>,
    provenance: BTreeMap<EvidenceId, EvidenceProvenance>,
    dependents_by_identity: BTreeMap<DependencyKey, BTreeSet<EvidenceId>>,
    dependents_by_evidence: BTreeMap<EvidenceId, BTreeSet<EvidenceId>>,
}

impl EvidenceGraph {
    /// Create an empty graph.
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert an immutable evidence record captured from an observation.
    ///
    /// A record whose observation source is empty is rejected, so no model or
    /// worker claim can become `Current` without an observation. This entry
    /// point records the record as [`EvidenceProvenance::Observed`]; a claim
    /// that is not an observation must go through
    /// [`EvidenceGraph::insert_with_provenance`] with its real class.
    ///
    /// # Errors
    ///
    /// Returns [`EvidenceGraphError`] when the record is invalid, duplicated,
    /// already superseded, references an unregistered dependency, or names an
    /// invalid supersession target.
    pub fn insert(&mut self, record: EvidenceRecord) -> Result<(), EvidenceGraphError> {
        self.insert_with_provenance(record, EvidenceProvenance::Observed)
    }

    /// Insert an immutable evidence record with an explicit provenance class.
    ///
    /// A [`EvidenceProvenance::ModelAuthored`] record is stored so the claim
    /// stays attributable, but it never supports completion: the query refuses
    /// it with [`CompletionRefusalKind::ModelAuthored`].
    ///
    /// # Errors
    ///
    /// The same errors as [`EvidenceGraph::insert`].
    pub fn insert_with_provenance(
        &mut self,
        record: EvidenceRecord,
        provenance: EvidenceProvenance,
    ) -> Result<(), EvidenceGraphError> {
        record
            .validate()
            .map_err(EvidenceGraphError::InvalidCapture)?;
        if let Some(subject) = record.missing_subjects().first().copied() {
            return Err(EvidenceGraphError::MissingObservationSubject {
                evidence_id: record.evidence_id.clone(),
                evidence_type: record.r#type,
                subject,
            });
        }
        let evidence_id = record.evidence_id.clone();
        if self.records.contains_key(&evidence_id) {
            return Err(EvidenceGraphError::DuplicateEvidence(evidence_id.clone()));
        }
        if let Some(superseded_by) = record.superseded_by.clone() {
            return Err(EvidenceGraphError::RecordAlreadySuperseded {
                evidence_id: evidence_id.clone(),
                superseded_by,
            });
        }

        let mut dependency_edges = Vec::new();
        let mut invalidated_by_dependency = None;
        for dependency_id in &record.dependency_ids {
            let dependency = self
                .dependencies
                .get(dependency_id)
                .ok_or_else(|| EvidenceGraphError::UnknownDependency(dependency_id.clone()))?;
            if dependency.evidence_id != evidence_id {
                return Err(EvidenceGraphError::DependencyEvidenceMismatch {
                    dependency_id: dependency_id.clone(),
                    expected: evidence_id.clone(),
                    actual: dependency.evidence_id.clone(),
                });
            }
            dependency_edges.push((
                dependency.dependency_type,
                dependency.dependency_identity.clone(),
            ));
            if invalidated_by_dependency.is_none() {
                invalidated_by_dependency = dependency.invalidation_reason.clone();
            }
        }

        if let Some(previous) = record.supersedes.clone() {
            if previous == evidence_id {
                return Err(EvidenceGraphError::SelfSupersession(evidence_id.clone()));
            }
            let previous_record = self
                .records
                .get(&previous)
                .ok_or_else(|| EvidenceGraphError::UnknownSupersession(previous.clone()))?;
            if let Some(superseded_by) = &previous_record.superseded_by {
                return Err(EvidenceGraphError::SupersessionTargetAlreadySuperseded {
                    evidence_id: previous,
                    superseded_by: superseded_by.clone(),
                });
            }
        }

        let supersedes = record.supersedes.clone();
        let declared_invalidation = record.invalidation_reason.clone();
        self.records.insert(evidence_id.clone(), record);
        self.provenance.insert(evidence_id.clone(), provenance);
        // A record that already carries an authority-written invalidation
        // reason is invalidated, never resurrected as `Current`: the reason
        // field is written only when the record stopped being current.
        let state = if let Some(reason) = declared_invalidation {
            RecordState {
                freshness: EvidenceFreshness::Invalidated,
                reason: Some(reason),
            }
        } else if let Some(reason) = invalidated_by_dependency {
            RecordState {
                freshness: EvidenceFreshness::Stale,
                reason: Some(reason),
            }
        } else {
            RecordState {
                freshness: EvidenceFreshness::Current,
                reason: None,
            }
        };
        self.states.insert(evidence_id.clone(), state);
        for (dependency_type, dependency_identity) in dependency_edges {
            self.dependents_by_identity
                .entry((dependency_type, dependency_identity))
                .or_default()
                .insert(evidence_id.clone());
        }

        if let Some(previous) = supersedes {
            if let Some(previous_record) = self.records.get_mut(&previous) {
                previous_record.superseded_by = Some(evidence_id.clone());
            }
            let reason = InvalidationReason::superseded(previous.clone(), evidence_id);
            // A superseded record is retired, not merely linked: leaving it
            // `Current` would let a record inserted afterwards depend on it
            // and stay supportable, because `add_evidence_dependency` reads
            // the prerequisite's freshness.
            if let Some(state) = self.states.get_mut(&previous) {
                state.freshness = EvidenceFreshness::Invalidated;
                state.reason = Some(reason.clone());
            }
            self.propagate([previous], &reason, false);
        }
        Ok(())
    }

    /// Register a dependency edge for an evidence record.
    ///
    /// Register every dependency before inserting the record that lists it:
    /// [`EvidenceGraph::insert`] rejects a `dependency_ids` entry that is not
    /// registered yet with [`EvidenceGraphError::UnknownDependency`]. A
    /// dependency that is already invalidated marks the record stale when the
    /// record arrives.
    ///
    /// Registering an edge after its record was inserted is allowed and keeps
    /// invalidation propagation working, but the immutable record keeps the
    /// `dependency_ids` view it was inserted with.
    ///
    /// # Errors
    ///
    /// Returns [`EvidenceGraphError::DuplicateDependency`] when the id is
    /// already registered.
    pub fn add_dependency(
        &mut self,
        dependency: EvidenceDependency,
    ) -> Result<(), EvidenceGraphError> {
        if self.dependencies.contains_key(&dependency.dependency_id) {
            return Err(EvidenceGraphError::DuplicateDependency(
                dependency.dependency_id.clone(),
            ));
        }
        let dependency_id = dependency.dependency_id.clone();
        let evidence_id = dependency.evidence_id.clone();
        let key = (
            dependency.dependency_type,
            dependency.dependency_identity.clone(),
        );
        let invalidation_reason = dependency.invalidation_reason.clone();
        self.dependencies.insert(dependency_id, dependency);
        self.dependents_by_identity
            .entry(key)
            .or_default()
            .insert(evidence_id.clone());
        if let Some(reason) = invalidation_reason {
            self.propagate([evidence_id], &reason, true);
        }
        Ok(())
    }

    /// Record that one evidence record depends on another.
    ///
    /// # Errors
    ///
    /// Returns [`EvidenceGraphError`] for unknown endpoints, a self edge, or
    /// an edge that would close a cycle.
    pub fn add_evidence_dependency(
        &mut self,
        dependent: EvidenceId,
        prerequisite: EvidenceId,
    ) -> Result<(), EvidenceGraphError> {
        if !self.records.contains_key(&dependent) {
            return Err(EvidenceGraphError::UnknownEvidence(dependent));
        }
        if !self.records.contains_key(&prerequisite) {
            return Err(EvidenceGraphError::UnknownEvidence(prerequisite));
        }
        if dependent == prerequisite {
            return Err(EvidenceGraphError::SelfEvidenceDependency(dependent));
        }
        if self.reaches(&dependent, &prerequisite) {
            return Err(EvidenceGraphError::EvidenceDependencyCycle {
                prerequisite,
                dependent,
            });
        }
        self.dependents_by_evidence
            .entry(prerequisite.clone())
            .or_default()
            .insert(dependent.clone());
        if let Some(state) = self.states.get(&prerequisite)
            && state.freshness != EvidenceFreshness::Current
        {
            let reason = InvalidationReason::evidence_invalidated(
                prerequisite,
                None,
                "the prerequisite evidence record is no longer current",
            );
            self.propagate([dependent], &reason, true);
        }
        Ok(())
    }

    /// Invalidate every dependency edge of one type and identity.
    ///
    /// The directly dependent records become `Stale` and every transitive
    /// dependent follows, each carrying the same deterministic reason.
    pub fn invalidate_dependency(
        &mut self,
        dependency_type: DependencyType,
        dependency_identity: &str,
        event_id: &str,
        detail: &str,
    ) -> InvalidationOutcome {
        let reason = InvalidationReason::dependency_changed(
            dependency_type,
            dependency_identity,
            event_id,
            detail,
        );
        let mut dependency_ids = BTreeSet::new();
        let mut roots = BTreeSet::new();
        for (dependency_id, dependency) in &mut self.dependencies {
            if dependency.dependency_type == dependency_type
                && dependency.dependency_identity == dependency_identity
                && dependency.invalidated_by_event_id.is_none()
            {
                dependency.invalidated_by_event_id = Some(event_id.to_string());
                dependency.invalidation_reason = Some(reason.clone());
                dependency_ids.insert(dependency_id.clone());
                roots.insert(dependency.evidence_id.clone());
            }
        }
        let invalidated = self.propagate(roots, &reason, true);
        InvalidationOutcome {
            root: InvalidationRoot::Dependency {
                dependency_type,
                dependency_identity: dependency_identity.to_string(),
                dependency_ids,
            },
            invalidated,
            reason,
        }
    }

    /// Explicitly invalidate one evidence record and everything downstream.
    pub fn invalidate_evidence(
        &mut self,
        evidence_id: &EvidenceId,
        event_id: &str,
        detail: &str,
    ) -> InvalidationOutcome {
        let reason = InvalidationReason::evidence_invalidated(
            evidence_id.clone(),
            Some(event_id.to_string()),
            detail,
        );
        let mut invalidated = BTreeSet::new();
        if let Some(state) = self.states.get_mut(evidence_id)
            && state.freshness != EvidenceFreshness::Invalidated
        {
            state.freshness = EvidenceFreshness::Invalidated;
            state.reason = Some(reason.clone());
            invalidated.insert(evidence_id.clone());
        }
        invalidated.extend(self.propagate([evidence_id.clone()], &reason, false));
        InvalidationOutcome {
            root: InvalidationRoot::Evidence(evidence_id.clone()),
            invalidated,
            reason,
        }
    }

    /// Answer whether one record may support completion, without evaluating
    /// time-based expiry.
    ///
    /// Only a `Current`, non-superseded record whose result passed, whose
    /// reproducibility is not `NOT_REPRODUCIBLE`, and whose provenance is an
    /// observation is supported; every other outcome is a typed refusal.
    ///
    /// A record that declares a `freshnessInterval` may already be expired
    /// even while it is still `Current`; use
    /// [`EvidenceGraph::completion_support_at`] to evaluate it at a supplied
    /// instant.
    pub fn completion_support(&self, evidence_id: &EvidenceId) -> CompletionSupport<'_> {
        let Some(record) = self.records.get(evidence_id) else {
            return CompletionSupport::Refused {
                refusal: CompletionRefusal {
                    evidence_id: evidence_id.clone(),
                    kind: CompletionRefusalKind::UnknownEvidence,
                },
            };
        };
        if let Some(superseded_by) = &record.superseded_by {
            return CompletionSupport::Refused {
                refusal: CompletionRefusal {
                    evidence_id: evidence_id.clone(),
                    kind: CompletionRefusalKind::Superseded {
                        superseded_by: superseded_by.clone(),
                    },
                },
            };
        }
        let state = self.states.get(evidence_id);
        match state.map(|state| state.freshness) {
            Some(EvidenceFreshness::Current) => {
                if record.result != EvidenceResult::Passed {
                    return CompletionSupport::Refused {
                        refusal: CompletionRefusal {
                            evidence_id: evidence_id.clone(),
                            kind: CompletionRefusalKind::NonPassingResult {
                                result: record.result,
                            },
                        },
                    };
                }
                if record.reproducibility_status == ReproducibilityStatus::NotReproducible {
                    return CompletionSupport::Refused {
                        refusal: CompletionRefusal {
                            evidence_id: evidence_id.clone(),
                            kind: CompletionRefusalKind::NotReproducible,
                        },
                    };
                }
                let provenance = self
                    .provenance
                    .get(evidence_id)
                    .copied()
                    .unwrap_or_default();
                if provenance != EvidenceProvenance::Observed {
                    return CompletionSupport::Refused {
                        refusal: CompletionRefusal {
                            evidence_id: evidence_id.clone(),
                            kind: CompletionRefusalKind::ModelAuthored { provenance },
                        },
                    };
                }
                CompletionSupport::Supported { record }
            }
            Some(EvidenceFreshness::Stale) => CompletionSupport::Refused {
                refusal: CompletionRefusal {
                    evidence_id: evidence_id.clone(),
                    kind: CompletionRefusalKind::Stale {
                        reason: state.and_then(|state| state.reason.clone()),
                    },
                },
            },
            Some(EvidenceFreshness::Invalidated) => CompletionSupport::Refused {
                refusal: CompletionRefusal {
                    evidence_id: evidence_id.clone(),
                    kind: CompletionRefusalKind::Invalidated {
                        reason: state.and_then(|state| state.reason.clone()),
                    },
                },
            },
            None => CompletionSupport::Refused {
                refusal: CompletionRefusal {
                    evidence_id: evidence_id.clone(),
                    kind: CompletionRefusalKind::UnknownEvidence,
                },
            },
        }
    }

    /// Answer whether one record may support completion at `now_ms`.
    ///
    /// A `Current` record whose declared `freshnessInterval` has elapsed at
    /// `now_ms` is refused as `Stale` with a deterministic expiry reason,
    /// without mutating the graph. The instant is supplied by the caller; the
    /// graph never reads a clock.
    pub fn completion_support_at(
        &self,
        evidence_id: &EvidenceId,
        now_ms: u64,
    ) -> CompletionSupport<'_> {
        let expired = match (self.records.get(evidence_id), self.states.get(evidence_id)) {
            (Some(record), Some(state))
                if state.freshness == EvidenceFreshness::Current
                    && record.is_expired_at(now_ms) =>
            {
                record
                    .expires_at_ms()
                    .map(|expires_at| InvalidationReason::expired(expires_at, now_ms))
            }
            _ => None,
        };
        if let Some(reason) = expired {
            return CompletionSupport::Refused {
                refusal: CompletionRefusal {
                    evidence_id: evidence_id.clone(),
                    kind: CompletionRefusalKind::Stale {
                        reason: Some(reason),
                    },
                },
            };
        }
        self.completion_support(evidence_id)
    }

    /// Answer whether every record of `required` may support completion.
    ///
    /// Each distinct id is queried once through
    /// [`EvidenceGraph::completion_support`] and every refusal is preserved,
    /// so a caller can report exactly which required evidence is missing,
    /// stale, invalidated, superseded, non-passing, not reproducible, or
    /// model-authored rather than a summary.
    pub fn completion_support_for_all(&self, required: &[EvidenceId]) -> CompletionSupportSummary {
        let queried: BTreeSet<EvidenceId> = required.iter().cloned().collect();
        let refusals = queried
            .iter()
            .filter_map(|evidence_id| match self.completion_support(evidence_id) {
                CompletionSupport::Supported { .. } => None,
                CompletionSupport::Refused { refusal } => Some(refusal),
            })
            .collect();
        CompletionSupportSummary { queried, refusals }
    }

    /// Answer whether every record of `required` may support completion at
    /// `now_ms`, evaluating each record's declared freshness interval.
    pub fn completion_support_for_all_at(
        &self,
        required: &[EvidenceId],
        now_ms: u64,
    ) -> CompletionSupportSummary {
        let queried: BTreeSet<EvidenceId> = required.iter().cloned().collect();
        let refusals = queried
            .iter()
            .filter_map(
                |evidence_id| match self.completion_support_at(evidence_id, now_ms) {
                    CompletionSupport::Supported { .. } => None,
                    CompletionSupport::Refused { refusal } => Some(refusal),
                },
            )
            .collect();
        CompletionSupportSummary { queried, refusals }
    }

    /// Mark every record whose declared freshness interval has elapsed at
    /// `now_ms` as `Stale`, together with its transitive dependents.
    ///
    /// Returns the ids newly marked stale. The instant is supplied by the
    /// caller, so the outcome is deterministic and replayable; a record
    /// without a `freshnessInterval` is never expired by time.
    pub fn expire_freshness(&mut self, now_ms: u64) -> BTreeSet<EvidenceId> {
        let expired: Vec<(EvidenceId, InvalidationReason)> = self
            .records
            .iter()
            .filter(|(evidence_id, record)| {
                self.states
                    .get(*evidence_id)
                    .is_some_and(|state| state.freshness == EvidenceFreshness::Current)
                    && record.is_expired_at(now_ms)
            })
            .filter_map(|(evidence_id, record)| {
                record.expires_at_ms().map(|expires_at| {
                    (
                        evidence_id.clone(),
                        InvalidationReason::expired(expires_at, now_ms),
                    )
                })
            })
            .collect();
        let mut newly_marked = BTreeSet::new();
        for (evidence_id, reason) in expired {
            if self.mark_stale(&evidence_id, &reason) {
                newly_marked.insert(evidence_id.clone());
                newly_marked.extend(self.propagate([evidence_id], &reason, false));
            }
        }
        newly_marked
    }

    /// The recorded provenance class of one record.
    pub fn provenance(&self, evidence_id: &EvidenceId) -> Option<EvidenceProvenance> {
        self.provenance.get(evidence_id).copied()
    }

    /// Borrow one record.
    pub fn record(&self, evidence_id: &EvidenceId) -> Option<&EvidenceRecord> {
        self.records.get(evidence_id)
    }

    /// Borrow one dependency.
    pub fn dependency(&self, dependency_id: &EvidenceDependencyId) -> Option<&EvidenceDependency> {
        self.dependencies.get(dependency_id)
    }

    /// The authority-assigned freshness of one record.
    pub fn freshness(&self, evidence_id: &EvidenceId) -> Option<EvidenceFreshness> {
        self.states.get(evidence_id).map(|state| state.freshness)
    }

    /// The authority-assigned invalidation reason of one record.
    pub fn invalidation_reason(&self, evidence_id: &EvidenceId) -> Option<&InvalidationReason> {
        self.states
            .get(evidence_id)
            .and_then(|state| state.reason.as_ref())
    }

    /// Mark `targets` stale when `include_roots` is set, and mark every
    /// transitive dependent stale in all cases.
    fn propagate(
        &mut self,
        roots: impl IntoIterator<Item = EvidenceId>,
        reason: &InvalidationReason,
        include_roots: bool,
    ) -> BTreeSet<EvidenceId> {
        let mut newly_marked = BTreeSet::new();
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        for root in roots {
            if include_roots && self.mark_stale(&root, reason) {
                newly_marked.insert(root.clone());
            }
            queue.push_back(root);
        }
        while let Some(current) = queue.pop_front() {
            if !visited.insert(current.clone()) {
                continue;
            }
            let dependents: Vec<EvidenceId> = self
                .dependents_by_evidence
                .get(&current)
                .map(|dependents| dependents.iter().cloned().collect())
                .unwrap_or_default();
            for dependent in dependents {
                if self.mark_stale(&dependent, reason) {
                    newly_marked.insert(dependent.clone());
                }
                queue.push_back(dependent);
            }
        }
        newly_marked
    }

    fn mark_stale(&mut self, evidence_id: &EvidenceId, reason: &InvalidationReason) -> bool {
        let Some(state) = self.states.get_mut(evidence_id) else {
            return false;
        };
        if state.freshness == EvidenceFreshness::Current {
            state.freshness = EvidenceFreshness::Stale;
            state.reason = Some(reason.clone());
            true
        } else {
            false
        }
    }

    /// Whether `target` is reachable from `from` by following dependents.
    fn reaches(&self, from: &EvidenceId, target: &EvidenceId) -> bool {
        let mut visited = BTreeSet::new();
        let mut stack = vec![from.clone()];
        while let Some(current) = stack.pop() {
            if !visited.insert(current.clone()) {
                continue;
            }
            if &current == target {
                return true;
            }
            if let Some(dependents) = self.dependents_by_evidence.get(&current) {
                stack.extend(dependents.iter().cloned());
            }
        }
        false
    }
}
