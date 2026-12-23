//! Behavioural tests for the M19/M20 evidence-side contracts: evidence kinds
//! and observation subjects, dependency-aware validation results, affected-test
//! selection, regression sharding, cached-result reuse, and observational-only
//! telemetry.

use std::collections::BTreeSet;

use nirman_domain::ids::{ArtifactId, EvidenceId, TaskId};
use nirman_evidence::{
    AffectedTestSelectionInputs, CachedTestResult, CommandOrSource, CompletionRefusalKind,
    EvidenceCaptureContext, EvidenceGraph, EvidenceGraphError, EvidenceProvenance, EvidenceRecord,
    EvidenceResult, EvidenceSubject, EvidenceType, RegressionShardingInputs, RuntimeTelemetry,
    TestCaseInputs, TestResultReuseKey, TokenUsage, ValidationOutcome, ValidationRefusal,
    ValidationResult,
};

fn record(id: &str, evidence_type: EvidenceType, result: EvidenceResult) -> EvidenceRecord {
    EvidenceRecord::from_observation(
        EvidenceId::new(id),
        TaskId::new("task-1"),
        "node-1",
        evidence_type,
        CommandOrSource::command("cargo test"),
        result,
        EvidenceCaptureContext::new(
            format!("event-{id}"),
            "operation-1",
            "session-1",
            "revision-1",
            "policy-1",
            "inputs-hash-1",
        ),
    )
    .expect("a record captured from an observation is valid")
}

fn set(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

#[test]
fn evidence_ledger_covers_every_m19_kind() {
    let kinds: BTreeSet<&str> = EvidenceType::ALL
        .iter()
        .map(|evidence_type| evidence_type.as_str())
        .collect();
    for required in [
        "command-result",
        "test-report",
        "build-artifact",
        "screenshot",
        "device-result",
        "security-scan",
        "review-finding",
        "user-approval",
        "environment-diagnostic",
    ] {
        assert!(
            kinds.contains(required),
            "the ledger must record {required}"
        );
    }
    assert_eq!(EvidenceType::ALL.len(), kinds.len(), "tokens are unique");
}

#[test]
fn subject_bearing_observations_are_rejected_at_admission() {
    let mut graph = EvidenceGraph::new();

    let mut build = record("build", EvidenceType::BuildArtifact, EvidenceResult::Passed);
    match graph.insert(build.clone()) {
        Err(EvidenceGraphError::MissingObservationSubject {
            subject,
            evidence_type,
            ..
        }) => {
            assert_eq!(subject, EvidenceSubject::Artifact);
            assert_eq!(evidence_type, EvidenceType::BuildArtifact);
        }
        other => panic!("a build observation without its artifact is rejected, got {other:?}"),
    }
    build.artifact_id = Some(ArtifactId::new("apk-1"));
    match graph.insert(build.clone()) {
        Err(EvidenceGraphError::MissingObservationSubject { subject, .. }) => {
            assert_eq!(subject, EvidenceSubject::Toolchain);
        }
        other => panic!("a build observation without its toolchain is rejected, got {other:?}"),
    }
    build.toolchain_lock_id = Some("toolchain-1".to_string());
    graph.insert(build).expect("a complete build observation");

    let screenshot = record("shot", EvidenceType::Screenshot, EvidenceResult::Passed);
    assert!(matches!(
        graph.insert(screenshot),
        Err(EvidenceGraphError::MissingObservationSubject {
            subject: EvidenceSubject::Preview,
            ..
        })
    ));

    let device = record("device", EvidenceType::DeviceResult, EvidenceResult::Passed);
    assert!(matches!(
        graph.insert(device),
        Err(EvidenceGraphError::MissingObservationSubject {
            subject: EvidenceSubject::Device,
            ..
        })
    ));

    let command = record(
        "command",
        EvidenceType::CommandResult,
        EvidenceResult::Passed,
    );
    assert!(
        command.missing_subjects().is_empty(),
        "a command result has no observation subject"
    );
    graph
        .insert(command)
        .expect("a command result needs no subject");
}

#[test]
fn validation_result_is_supported_by_current_observed_evidence() {
    let mut graph = EvidenceGraph::new();
    graph
        .insert(record(
            "test-1",
            EvidenceType::TestReport,
            EvidenceResult::Passed,
        ))
        .expect("insert");

    let result = ValidationResult::new(
        TaskId::new("task-1"),
        "node-1",
        "check-1",
        "rev-1",
        ValidationOutcome::Verified,
        vec![EvidenceId::new("test-1")],
    );

    let support = result.support(&graph);
    assert!(support.is_supported(), "{:?}", support.refusals);
}

#[test]
fn model_summary_cannot_support_a_validation_result() {
    let mut graph = EvidenceGraph::new();
    graph
        .insert_with_provenance(
            record(
                "summary",
                EvidenceType::ReviewFinding,
                EvidenceResult::Passed,
            ),
            EvidenceProvenance::ModelAuthored,
        )
        .expect("the claim is stored so it stays attributable");

    let result = ValidationResult::new(
        TaskId::new("task-1"),
        "node-1",
        "check-1",
        "rev-1",
        ValidationOutcome::Verified,
        vec![EvidenceId::new("summary")],
    );

    let support = result.support(&graph);
    assert!(!support.is_supported(), "a model summary is not evidence");
    let refused = support
        .refusals
        .iter()
        .find_map(|refusal| match refusal {
            ValidationRefusal::EvidenceRefused(summary) => Some(summary),
            _ => None,
        })
        .expect("the evidence refusal is reported");
    assert!(
        refused
            .refusals
            .iter()
            .any(|refusal| matches!(refusal.kind, CompletionRefusalKind::ModelAuthored { .. }))
    );
}

#[test]
fn validation_result_without_evidence_or_with_unrun_tests_is_refused() {
    let graph = EvidenceGraph::new();

    let empty = ValidationResult::new(
        TaskId::new("task-1"),
        "node-1",
        "check-1",
        "rev-1",
        ValidationOutcome::Verified,
        Vec::new(),
    );
    assert!(
        empty
            .support(&graph)
            .refusals
            .contains(&ValidationRefusal::NoEvidence)
    );

    let mut unrun = ValidationResult::new(
        TaskId::new("task-1"),
        "node-1",
        "check-2",
        "rev-1",
        ValidationOutcome::Verified,
        vec![EvidenceId::new("missing")],
    );
    unrun.tests_affected = set(&["t1", "t2"]);
    unrun.tests_run = set(&["t1"]);
    assert!(
        unrun
            .support(&graph)
            .refusals
            .contains(&ValidationRefusal::UnrunAffectedTests(set(&["t2"])))
    );

    let non_verifying = ValidationResult::new(
        TaskId::new("task-1"),
        "node-1",
        "check-3",
        "rev-1",
        ValidationOutcome::Unavailable,
        vec![EvidenceId::new("missing")],
    );
    assert!(non_verifying.support(&graph).refusals.contains(
        &ValidationRefusal::NonVerifyingOutcome(ValidationOutcome::Unavailable)
    ));
}

#[test]
fn expired_evidence_refuses_validation_at_query_time() {
    let mut graph = EvidenceGraph::new();
    let mut evidence = record("test-1", EvidenceType::TestReport, EvidenceResult::Passed);
    evidence.captured_at = 1_000;
    evidence.freshness_interval = Some(500);
    graph.insert(evidence).expect("insert");

    let mut result = ValidationResult::new(
        TaskId::new("task-1"),
        "node-1",
        "check-1",
        "rev-1",
        ValidationOutcome::Verified,
        vec![EvidenceId::new("test-1")],
    );
    result.recorded_at_ms = 1_000;
    result.freshness_interval_ms = Some(1_000);

    assert!(result.support_at(&graph, 1_200).is_supported());
    let support = result.support_at(&graph, 1_500);
    assert!(!support.is_supported(), "expired evidence cannot validate");
    assert!(support.refusals.iter().any(|refusal| matches!(
        refusal,
        ValidationRefusal::EvidenceRefused(summary)
            if summary.refusals.iter().any(|refusal| matches!(
                refusal.kind,
                CompletionRefusalKind::Stale { .. }
            ))
    )));

    result.freshness_interval_ms = Some(100);
    assert!(
        result
            .support_at(&graph, 1_100)
            .refusals
            .iter()
            .any(|refusal| matches!(refusal, ValidationRefusal::Expired { .. }))
    );
}

#[test]
fn affected_test_selection_uses_all_six_inputs() {
    let mut inputs = AffectedTestSelectionInputs {
        changed_files: set(&["Main.kt"]),
        changed_symbols: set(&["Greeting"]),
        changed_routes: set(&["/home"]),
        changed_fixtures: set(&["db-seed"]),
        changed_configuration: set(&["build.gradle"]),
        recent_failure_fingerprints: set(&["fp-1"]),
    };

    let mut by_file = TestCaseInputs::new("t-file");
    by_file.source_files = set(&["Main.kt"]);
    let mut by_symbol = TestCaseInputs::new("t-symbol");
    by_symbol.symbols = set(&["Greeting"]);
    let mut by_route = TestCaseInputs::new("t-route");
    by_route.routes = set(&["/home"]);
    let mut by_fixture = TestCaseInputs::new("t-fixture");
    by_fixture.fixtures = set(&["db-seed"]);
    let mut by_config = TestCaseInputs::new("t-config");
    by_config.configuration = set(&["build.gradle"]);
    let mut by_failure = TestCaseInputs::new("t-failure");
    by_failure.failure_fingerprint = Some("fp-1".to_string());
    let untouched = TestCaseInputs::new("t-clean");

    let tests = [
        by_file, by_symbol, by_route, by_fixture, by_config, by_failure, untouched,
    ];
    let selected: Vec<&str> = inputs
        .select(&tests)
        .into_iter()
        .map(|test| test.test_id.as_str())
        .collect();
    assert_eq!(
        selected,
        vec![
            "t-config",
            "t-failure",
            "t-file",
            "t-fixture",
            "t-route",
            "t-symbol"
        ]
    );

    inputs.changed_files.clear();
    assert!(
        !inputs.is_affected(&tests[0]),
        "an input that no longer changed does not select its test"
    );
}

#[test]
fn cached_result_reuse_requires_every_identity_component() {
    let key = TestResultReuseKey {
        source_revision: "rev-1".to_string(),
        environment_fingerprint: "env-1".to_string(),
        dependency_lock: "lock-1".to_string(),
        test_configuration: "config-1".to_string(),
        relevant_inputs_hash: "hash-1".to_string(),
    };
    let cached = CachedTestResult {
        test_id: "t1".to_string(),
        key: key.clone(),
        passed: true,
    };
    assert!(cached.is_reusable_for(&key));

    let mut changed = key.clone();
    changed.environment_fingerprint = "env-2".to_string();
    assert!(
        !cached.is_reusable_for(&changed),
        "a changed environment re-runs"
    );

    let mut changed = key.clone();
    changed.relevant_inputs_hash = "hash-2".to_string();
    assert!(!cached.is_reusable_for(&changed), "changed inputs re-run");
}

#[test]
fn regression_shards_keep_dependents_together_and_are_deterministic() {
    let mut a = TestCaseInputs::new("a");
    a.fixtures = set(&["shared-db"]);
    let mut b = TestCaseInputs::new("b");
    b.fixtures = set(&["shared-db"]);
    let c = TestCaseInputs::new("c");
    let d = TestCaseInputs::new("d");

    let tests = [a, b, c, d];
    let inputs = RegressionShardingInputs {
        tests: &tests,
        shard_count: 2,
    };
    let shards = inputs.shard();
    assert_eq!(shards, inputs.shard(), "sharding is deterministic");
    assert_eq!(shards.len(), 2);
    let shard_of = |test: &str| {
        shards
            .iter()
            .find(|shard| shard.test_ids.iter().any(|id| id == test))
            .map(|shard| shard.index)
    };
    assert_eq!(
        shard_of("a"),
        shard_of("b"),
        "tests sharing a fixture never run in different shards"
    );
    assert_ne!(shard_of("a"), shard_of("c"), "independent tests are split");
    let total: usize = shards.iter().map(|shard| shard.test_ids.len()).sum();
    assert_eq!(total, 4, "every test is assigned exactly once");
}

#[test]
fn telemetry_is_observational_only() {
    let telemetry = RuntimeTelemetry {
        sampled_at_ms: 1_000,
        elapsed_ms: 999_999,
        turns: 10_000,
        provider_requests: 10_000,
        retries: 12,
        token_usage: Some(TokenUsage {
            input_tokens: 1_000_000,
            output_tokens: 1_000_000,
            reasoning_tokens: Some(1_000_000),
        }),
        resource_usage: None,
        active_workers: 64,
        last_checkpoint_id: None,
        current_blocker: None,
        next_action: Some("keep going".to_string()),
    };
    assert_eq!(telemetry.active_workers, 64);
    assert_eq!(RuntimeTelemetry::default().active_workers, 0);

    // Telemetry is not an input to the completion-support query: with no
    // evidence, the query refuses regardless of how much work telemetry
    // reports.
    let graph = EvidenceGraph::new();
    let summary = graph.completion_support_for_all(&[EvidenceId::new("anything")]);
    assert!(!summary.is_supported());
    assert_eq!(summary.refusals.len(), 1);

    let empty = graph.completion_support_for_all(&[]);
    assert!(
        !empty.is_supported(),
        "an empty requirement set cannot prove completion"
    );
}
