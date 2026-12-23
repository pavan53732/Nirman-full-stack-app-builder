//! Behavioural tests for the evidence dependency graph, supersession, and the
//! completion-support query.

use std::collections::BTreeSet;

use nirman_domain::ids::{EvidenceId, TaskId};
use nirman_evidence::{
    CommandOrSource, CompletionRefusalKind, CompletionSupport, DependencyType,
    EvidenceCaptureContext, EvidenceCaptureError, EvidenceDependency, EvidenceDependencyId,
    EvidenceFreshness, EvidenceGraph, EvidenceGraphError, EvidenceProvenance, EvidenceRecord,
    EvidenceResult, EvidenceType, InvalidationCause, InvalidationReason, ReproducibilityStatus,
};

fn context(id: &str) -> EvidenceCaptureContext {
    EvidenceCaptureContext::new(
        format!("event-{id}"),
        "operation-1",
        "session-1",
        "revision-1",
        "policy-1",
        "inputs-hash-1",
    )
}

fn record(id: &str) -> EvidenceRecord {
    EvidenceRecord::from_observation(
        EvidenceId::new(id),
        TaskId::new("task-1"),
        "node-1",
        EvidenceType::CommandResult,
        CommandOrSource::command("cargo test"),
        EvidenceResult::Passed,
        context(id),
    )
    .expect("a record captured from an observation is valid")
}

fn dependency(
    id: &str,
    evidence: &str,
    dependency_type: DependencyType,
    identity: &str,
) -> EvidenceDependency {
    EvidenceDependency::new(
        EvidenceDependencyId::new(id),
        EvidenceId::new(evidence),
        dependency_type,
        identity,
        "event-valid-from",
    )
}

#[test]
fn current_evidence_supports_completion() {
    let mut graph = EvidenceGraph::new();
    graph.insert(record("a")).expect("insert");

    let support = graph.completion_support(&EvidenceId::new("a"));
    assert!(support.is_supported());
    assert_eq!(
        support.record().map(|record| record.evidence_id.as_str()),
        Some("a")
    );
}

#[test]
fn dependency_invalidation_propagates_transitively() {
    let mut graph = EvidenceGraph::new();
    graph
        .add_dependency(dependency("dep-a", "a", DependencyType::Source, "rev-1"))
        .expect("dependency");
    let mut a = record("a");
    a.dependency_ids.push(EvidenceDependencyId::new("dep-a"));
    a.project_revision = "rev-1".to_string();
    graph.insert(a).expect("insert a");
    graph.insert(record("b")).expect("insert b");
    graph.insert(record("c")).expect("insert c");
    graph
        .add_evidence_dependency(EvidenceId::new("b"), EvidenceId::new("a"))
        .expect("b depends on a");
    graph
        .add_evidence_dependency(EvidenceId::new("c"), EvidenceId::new("b"))
        .expect("c depends on b");

    let outcome = graph.invalidate_dependency(
        DependencyType::Source,
        "rev-1",
        "event-9",
        "source revision changed",
    );

    for id in ["a", "b", "c"] {
        assert_eq!(
            graph.freshness(&EvidenceId::new(id)),
            Some(EvidenceFreshness::Stale),
            "{id} must be stale"
        );
    }
    assert_eq!(outcome.invalidated.len(), 3);
    let reason = graph
        .invalidation_reason(&EvidenceId::new("c"))
        .expect("transitive reason");
    assert!(matches!(
        reason.cause,
        InvalidationCause::DependencyChanged { .. }
    ));
    let dependency = graph
        .dependency(&EvidenceDependencyId::new("dep-a"))
        .expect("dependency record");
    assert_eq!(
        dependency.invalidated_by_event_id.as_deref(),
        Some("event-9")
    );
    assert!(!dependency.is_valid());
}

#[test]
fn stale_evidence_is_refused_for_completion() {
    let mut graph = EvidenceGraph::new();
    graph
        .add_dependency(dependency("dep-a", "a", DependencyType::Policy, "policy-2"))
        .expect("dependency");
    let mut a = record("a");
    a.dependency_ids.push(EvidenceDependencyId::new("dep-a"));
    graph.insert(a).expect("insert");
    graph.invalidate_dependency(
        DependencyType::Policy,
        "policy-2",
        "event-10",
        "validation policy changed",
    );

    match graph.completion_support(&EvidenceId::new("a")) {
        CompletionSupport::Refused { refusal } => {
            assert_eq!(refusal.evidence_id.as_str(), "a");
            match refusal.kind {
                CompletionRefusalKind::Stale { reason } => {
                    assert!(reason.is_some(), "a stale refusal carries its reason");
                }
                other => panic!("expected a stale refusal, got {other:?}"),
            }
        }
        CompletionSupport::Supported { .. } => panic!("stale evidence must not support completion"),
    }
}

#[test]
fn newer_record_supersedes_older_and_blocks_its_completion() {
    let mut graph = EvidenceGraph::new();
    graph.insert(record("old")).expect("insert old");
    let mut newer = record("new");
    newer.supersedes = Some(EvidenceId::new("old"));
    graph.insert(newer).expect("insert new");

    let old = graph.record(&EvidenceId::new("old")).expect("old record");
    assert_eq!(old.superseded_by, Some(EvidenceId::new("new")));
    assert!(
        graph
            .completion_support(&EvidenceId::new("new"))
            .is_supported()
    );
    match graph.completion_support(&EvidenceId::new("old")) {
        CompletionSupport::Refused { refusal } => match refusal.kind {
            CompletionRefusalKind::Superseded { superseded_by } => {
                assert_eq!(superseded_by.as_str(), "new");
            }
            other => panic!("expected a superseded refusal, got {other:?}"),
        },
        CompletionSupport::Supported { .. } => {
            panic!("a superseded record cannot support completion")
        }
    }
}

#[test]
fn supersession_makes_dependents_stale() {
    let mut graph = EvidenceGraph::new();
    graph.insert(record("old")).expect("insert old");
    graph.insert(record("dependent")).expect("insert dependent");
    graph
        .add_evidence_dependency(EvidenceId::new("dependent"), EvidenceId::new("old"))
        .expect("dependency");
    let mut newer = record("new");
    newer.supersedes = Some(EvidenceId::new("old"));
    graph.insert(newer).expect("insert new");

    assert_eq!(
        graph.freshness(&EvidenceId::new("dependent")),
        Some(EvidenceFreshness::Stale)
    );
    assert!(
        !graph
            .completion_support(&EvidenceId::new("dependent"))
            .is_supported()
    );
}

#[test]
fn explicit_invalidation_marks_the_target_and_dependents() {
    let mut graph = EvidenceGraph::new();
    graph.insert(record("a")).expect("insert a");
    graph.insert(record("b")).expect("insert b");
    graph
        .add_evidence_dependency(EvidenceId::new("b"), EvidenceId::new("a"))
        .expect("b depends on a");

    let outcome = graph.invalidate_evidence(&EvidenceId::new("a"), "event-11", "contradicted");

    assert_eq!(
        graph.freshness(&EvidenceId::new("a")),
        Some(EvidenceFreshness::Invalidated)
    );
    assert_eq!(
        graph.freshness(&EvidenceId::new("b")),
        Some(EvidenceFreshness::Stale)
    );
    assert_eq!(outcome.invalidated.len(), 2);
}

#[test]
fn empty_observation_source_is_rejected_at_capture_and_insert() {
    let captured = EvidenceRecord::from_observation(
        EvidenceId::new("a"),
        TaskId::new("task-1"),
        "node-1",
        EvidenceType::TestReport,
        CommandOrSource::command("cargo test"),
        EvidenceResult::Passed,
        EvidenceCaptureContext::new(
            "   ",
            "operation-1",
            "session-1",
            "revision-1",
            "policy-1",
            "hash-1",
        ),
    );
    assert_eq!(
        captured.expect_err("empty source is rejected"),
        EvidenceCaptureError::EmptyObservationSource
    );

    let mut graph = EvidenceGraph::new();
    let mut mutable_record = record("a");
    mutable_record.source_event_id.clear();
    assert!(matches!(
        graph.insert(mutable_record),
        Err(EvidenceGraphError::InvalidCapture(
            EvidenceCaptureError::EmptyObservationSource
        ))
    ));
    assert!(
        !graph
            .completion_support(&EvidenceId::new("a"))
            .is_supported()
    );
}

#[test]
fn empty_mandatory_identity_fields_are_rejected_at_capture_and_insert() {
    fn clear_operation(record: &mut EvidenceRecord) {
        record.operation_id.clear();
    }
    fn clear_session(record: &mut EvidenceRecord) {
        record.session_id = "  ".to_owned();
    }
    fn clear_revision(record: &mut EvidenceRecord) {
        record.project_revision.clear();
    }
    fn clear_policy(record: &mut EvidenceRecord) {
        record.validation_policy_version.clear();
    }
    fn clear_inputs_hash(record: &mut EvidenceRecord) {
        record.inputs_hash = " ".to_owned();
    }

    type FieldCase = (&'static str, EvidenceCaptureError, fn(&mut EvidenceRecord));
    let cases: [FieldCase; 5] = [
        (
            "operation",
            EvidenceCaptureError::EmptyOperationId,
            clear_operation,
        ),
        (
            "session",
            EvidenceCaptureError::EmptySessionId,
            clear_session,
        ),
        (
            "revision",
            EvidenceCaptureError::EmptyProjectRevision,
            clear_revision,
        ),
        (
            "policy",
            EvidenceCaptureError::EmptyValidationPolicyVersion,
            clear_policy,
        ),
        (
            "inputs hash",
            EvidenceCaptureError::EmptyInputsHash,
            clear_inputs_hash,
        ),
    ];
    for (field, expected, clear) in cases {
        let mut invalid_context = context("a");
        match field {
            "operation" => invalid_context.operation_id.clear(),
            "session" => invalid_context.session_id.clear(),
            "revision" => invalid_context.project_revision.clear(),
            "policy" => invalid_context.validation_policy_version.clear(),
            "inputs hash" => invalid_context.inputs_hash.clear(),
            other => panic!("no context mutation for {other}"),
        }
        let captured = EvidenceRecord::from_observation(
            EvidenceId::new("a"),
            TaskId::new("task-1"),
            "node-1",
            EvidenceType::TestReport,
            CommandOrSource::command("cargo test"),
            EvidenceResult::Passed,
            invalid_context,
        );
        assert_eq!(
            captured.expect_err("empty mandatory field is rejected"),
            expected,
            "{field} must be required at capture"
        );

        let mut graph = EvidenceGraph::new();
        let mut mutable_record = record("a");
        clear(&mut mutable_record);
        assert!(
            matches!(
                graph.insert(mutable_record),
                Err(EvidenceGraphError::InvalidCapture(error)) if error == expected
            ),
            "{field} must be rejected at insert"
        );
    }
}

#[test]
fn evidence_dependency_cycle_is_rejected() {
    let mut graph = EvidenceGraph::new();
    graph.insert(record("a")).expect("insert a");
    graph.insert(record("b")).expect("insert b");
    graph
        .add_evidence_dependency(EvidenceId::new("b"), EvidenceId::new("a"))
        .expect("b depends on a");

    assert!(matches!(
        graph.add_evidence_dependency(EvidenceId::new("a"), EvidenceId::new("b")),
        Err(EvidenceGraphError::EvidenceDependencyCycle { .. })
    ));
}

#[test]
fn duplicate_records_and_unknown_dependencies_are_rejected() {
    let mut graph = EvidenceGraph::new();
    graph.insert(record("a")).expect("insert a");
    assert!(matches!(
        graph.insert(record("a")),
        Err(EvidenceGraphError::DuplicateEvidence(_))
    ));

    let mut orphan = record("b");
    orphan
        .dependency_ids
        .push(EvidenceDependencyId::new("missing"));
    assert!(matches!(
        graph.insert(orphan),
        Err(EvidenceGraphError::UnknownDependency(_))
    ));
}

#[test]
fn invalidation_is_deterministic() {
    fn scenario() -> nirman_evidence::InvalidationOutcome {
        let mut graph = EvidenceGraph::new();
        graph
            .add_dependency(dependency(
                "dep-a",
                "a",
                DependencyType::Toolchain,
                "lock-1",
            ))
            .expect("dependency");
        let mut a = record("a");
        a.dependency_ids.push(EvidenceDependencyId::new("dep-a"));
        graph.insert(a).expect("insert a");
        graph.insert(record("b")).expect("insert b");
        graph
            .add_evidence_dependency(EvidenceId::new("b"), EvidenceId::new("a"))
            .expect("dependency");
        graph.invalidate_dependency(
            DependencyType::Toolchain,
            "lock-1",
            "event-12",
            "toolchain lock changed",
        )
    }

    assert_eq!(scenario(), scenario());
}

#[test]
fn non_passing_results_are_refused_for_completion() {
    for result in [
        EvidenceResult::Failed,
        EvidenceResult::Inconclusive,
        EvidenceResult::Error,
    ] {
        let mut graph = EvidenceGraph::new();
        let mut record = record("a");
        record.result = result;
        graph.insert(record).expect("insert");

        match graph.completion_support(&EvidenceId::new("a")) {
            CompletionSupport::Refused { refusal } => match refusal.kind {
                CompletionRefusalKind::NonPassingResult { result: refused } => {
                    assert_eq!(refused, result, "the refusal names the recorded result");
                }
                other => panic!("expected a non-passing refusal for {result}, got {other:?}"),
            },
            CompletionSupport::Supported { .. } => {
                panic!("{result} evidence must not support completion")
            }
        }
    }
}

#[test]
fn not_reproducible_evidence_is_refused_for_completion() {
    let mut graph = EvidenceGraph::new();
    let mut unreproducible = record("a");
    unreproducible.reproducibility_status = ReproducibilityStatus::NotReproducible;
    graph.insert(unreproducible).expect("insert");

    match graph.completion_support(&EvidenceId::new("a")) {
        CompletionSupport::Refused { refusal } => {
            assert_eq!(refusal.kind, CompletionRefusalKind::NotReproducible);
        }
        CompletionSupport::Supported { .. } => {
            panic!("not-reproducible evidence must not support completion")
        }
    }

    let mut reproducible = EvidenceGraph::new();
    let mut reproducible_record = record("b");
    reproducible_record.reproducibility_status = ReproducibilityStatus::RebuildMatched;
    reproducible.insert(reproducible_record).expect("insert");
    assert!(
        reproducible
            .completion_support(&EvidenceId::new("b"))
            .is_supported()
    );
}

#[test]
fn model_authored_evidence_is_refused_for_completion() {
    assert_eq!(
        EvidenceProvenance::default(),
        EvidenceProvenance::ModelAuthored,
        "the undeclared class is the safe one"
    );

    let mut graph = EvidenceGraph::new();
    graph
        .insert_with_provenance(record("claim"), EvidenceProvenance::default())
        .expect("insert");

    match graph.completion_support(&EvidenceId::new("claim")) {
        CompletionSupport::Refused { refusal } => match refusal.kind {
            CompletionRefusalKind::ModelAuthored { provenance } => {
                assert_eq!(provenance, EvidenceProvenance::ModelAuthored);
            }
            other => panic!("expected a model-authored refusal, got {other:?}"),
        },
        CompletionSupport::Supported { .. } => {
            panic!("a model-authored claim must not support completion")
        }
    }

    graph.insert(record("observed")).expect("insert");
    assert_eq!(
        graph.provenance(&EvidenceId::new("observed")),
        Some(EvidenceProvenance::Observed)
    );
    assert!(
        graph
            .completion_support(&EvidenceId::new("observed"))
            .is_supported()
    );
}

#[test]
fn expired_evidence_is_refused_at_query_time() {
    let mut graph = EvidenceGraph::new();
    let mut record = record("a");
    record.captured_at = 1_000;
    record.freshness_interval = Some(500);
    graph.insert(record).expect("insert");
    let evidence_id = EvidenceId::new("a");

    assert!(
        graph
            .completion_support_at(&evidence_id, 1_499)
            .is_supported(),
        "the record is inside its valid window before the expiry instant"
    );

    match graph.completion_support_at(&evidence_id, 1_500) {
        CompletionSupport::Refused { refusal } => match refusal.kind {
            CompletionRefusalKind::Stale {
                reason: Some(reason),
            } => {
                assert_eq!(
                    reason.cause,
                    InvalidationCause::Expired {
                        expires_at_ms: 1_500,
                        evaluated_at_ms: 1_500,
                    }
                );
            }
            other => panic!("expected a stale refusal with an expiry reason, got {other:?}"),
        },
        CompletionSupport::Supported { .. } => {
            panic!("expired evidence must not support completion")
        }
    }

    assert_eq!(
        graph.freshness(&evidence_id),
        Some(EvidenceFreshness::Current),
        "the query evaluates expiry without mutating the graph"
    );
}

#[test]
fn expire_freshness_marks_expired_records_and_dependents_stale() {
    let mut graph = EvidenceGraph::new();
    let mut expiring = record("a");
    expiring.captured_at = 100;
    expiring.freshness_interval = Some(50);
    graph.insert(expiring).expect("insert a");
    graph.insert(record("b")).expect("insert b");
    graph
        .add_evidence_dependency(EvidenceId::new("b"), EvidenceId::new("a"))
        .expect("b depends on a");

    let marked = graph.expire_freshness(150);
    assert_eq!(
        marked,
        BTreeSet::from([EvidenceId::new("a"), EvidenceId::new("b")])
    );
    assert_eq!(
        graph.freshness(&EvidenceId::new("a")),
        Some(EvidenceFreshness::Stale)
    );
    assert_eq!(
        graph.freshness(&EvidenceId::new("b")),
        Some(EvidenceFreshness::Stale)
    );
    assert!(matches!(
        graph
            .invalidation_reason(&EvidenceId::new("a"))
            .map(|reason| &reason.cause),
        Some(InvalidationCause::Expired { .. })
    ));
    assert!(
        !graph
            .completion_support(&EvidenceId::new("a"))
            .is_supported()
    );
    assert!(
        graph.expire_freshness(200).is_empty(),
        "expiry is idempotent"
    );
}

#[test]
fn supersession_retires_the_record_and_late_dependents() {
    let mut graph = EvidenceGraph::new();
    graph.insert(record("old")).expect("insert old");
    let mut newer = record("new");
    newer.supersedes = Some(EvidenceId::new("old"));
    graph.insert(newer).expect("insert new");

    assert_eq!(
        graph.freshness(&EvidenceId::new("old")),
        Some(EvidenceFreshness::Invalidated),
        "a superseded record is retired, not left Current"
    );
    assert!(matches!(
        graph
            .invalidation_reason(&EvidenceId::new("old"))
            .map(|reason| &reason.cause),
        Some(InvalidationCause::Superseded { .. })
    ));

    graph.insert(record("late")).expect("insert late");
    graph
        .add_evidence_dependency(EvidenceId::new("late"), EvidenceId::new("old"))
        .expect("late depends on old");
    assert_eq!(
        graph.freshness(&EvidenceId::new("late")),
        Some(EvidenceFreshness::Stale),
        "a dependent added after supersession must not stay Current"
    );
    assert!(
        !graph
            .completion_support(&EvidenceId::new("late"))
            .is_supported()
    );
}

#[test]
fn a_record_carrying_an_invalidation_reason_is_not_current() {
    let mut graph = EvidenceGraph::new();
    let mut retired = record("a");
    retired.invalidation_reason = Some(InvalidationReason::explicit(
        "contradicted by a later observation",
    ));
    graph.insert(retired).expect("insert");

    assert_eq!(
        graph.freshness(&EvidenceId::new("a")),
        Some(EvidenceFreshness::Invalidated),
        "a record that already declares invalidation is never resurrected as Current"
    );
    match graph.completion_support(&EvidenceId::new("a")) {
        CompletionSupport::Refused { refusal } => match refusal.kind {
            CompletionRefusalKind::Invalidated { reason } => {
                assert!(reason.is_some(), "the declared reason is preserved");
            }
            other => panic!("expected an invalidated refusal, got {other:?}"),
        },
        CompletionSupport::Supported { .. } => {
            panic!("an invalidated record must not support completion")
        }
    }
}

#[test]
fn a_dependency_with_only_a_reason_is_not_valid() {
    let mut edge = dependency("dep-a", "a", DependencyType::Source, "rev-1");
    assert!(edge.is_valid());
    edge.invalidation_reason = Some(InvalidationReason::explicit("source changed"));
    assert!(
        !edge.is_valid(),
        "the graph treats a reasoned dependency as retired even without an event id"
    );
}

#[test]
fn dependency_must_be_registered_before_the_record_lists_it() {
    let mut graph = EvidenceGraph::new();
    let mut early = record("a");
    early
        .dependency_ids
        .push(EvidenceDependencyId::new("dep-a"));
    assert!(
        matches!(
            graph.insert(early),
            Err(EvidenceGraphError::UnknownDependency(_))
        ),
        "a record cannot be inserted before its dependency is registered"
    );

    graph
        .add_dependency(dependency("dep-a", "a", DependencyType::Source, "rev-1"))
        .expect("dependency");
    let mut late = record("a");
    late.dependency_ids.push(EvidenceDependencyId::new("dep-a"));
    graph
        .insert(late)
        .expect("the documented add-then-insert order succeeds");
}
