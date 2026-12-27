//! `TEST-CHANGE-001` — the M122 Change Intelligence exit gate
//! (BS §83, TA §87, `CONTRACT.RUNTIME.CHANGE_INTELLIGENCE`).
//!
//! It proves, against the durable SQLite ledger and the read-only projector:
//! A. one complete report per committed `ConstructionTransaction`;
//! B. actual changed files and the causal requirement/goal provenance;
//! C. runtime, test, and preview impact;
//! D. evidence invalidation and retention;
//! E. the authoritative verification summary;
//! F. read-only projector boundary and no fabricated fields;
//! G. stale-revision and inconsistent-source rejection;
//! H. restart persistence and revision addressability;
//! I. the recommended next step stays advisory;
//! J. the projector-failure and recovery lifecycle (steps 1–6);
//! K. invalid status transitions are rejected;
//! L. a crash after commit but before projection leaves exactly one
//!    `INCOMPLETE` record, recovery reconstructs it, and a repeated scan
//!    creates no duplicate;
//! M. the ADR-251 no-op commit boundary and project-scoped history, as far as
//!    this tree implements it (clauses 10–12 are a documented GAP: they belong
//!    to `ConstructionTransactionManager`, which is unimplemented here);
//! N. the invalidation projection the projector exposes (TA §87.3). The
//!    requirement-revision invalidation matrix of TA §44.3.3.1 is a documented
//!    GAP: `RequirementDelta`, the impact graph, and
//!    `ChangeIntelligenceEngine` are not implemented in this tree.

use std::path::PathBuf;

use nirman_context::{
    ChangeCauseType, ChangeImpactReport, ChangeIntelligenceProjector, ChangeInvalidationProjection,
    ChangeProjectionInputs, ChangeReportRecord, ProjectionEvidence, ProjectionGap,
    ProjectionImpact, ProjectionOutcome, ProjectionPreview, ProjectionRecovery,
    ProjectionTransaction, ProjectionValidation,
};
use nirman_control_plane::{
    CHANGE_REPORT_STATUS_COMPLETE, CHANGE_REPORT_STATUS_INCOMPLETE,
    CHANGE_REPORT_STATUS_UNRESOLVED, ChangeIntelligenceStoreError, ChangeRecoveryReason,
    ChangeReportRecordRow, CommittedChangeUnitRow, Ledger, RecoveryAuthority, default_record_id,
};

const NOW: &str = "2026-12-27T00:00:00Z";
const LATER: &str = "2026-12-27T00:00:05Z";

fn temp_db(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("nirman-m122-tests");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{name}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

fn unit(transaction: &str, project: &str, before: &str, after: &str) -> CommittedChangeUnitRow {
    CommittedChangeUnitRow {
        transaction_id: transaction.into(),
        project_id: project.into(),
        project_revision_before: before.into(),
        project_revision_after: after.into(),
        requirement_ids: vec!["req-1".into()],
        cause_type: "REQUIREMENT".into(),
        cause_id: "req-1".into(),
        changed: vec!["added HomeScreen".into()],
        files: vec!["src/main/java/app/HomeScreen.kt".into()],
        committed_at: NOW.into(),
    }
}

fn commit(ledger: &Ledger, unit: &CommittedChangeUnitRow) -> ChangeReportRecordRow {
    ledger
        .commit_change_report_unit(unit, &default_record_id(&unit.transaction_id), NOW)
        .expect("committed mutation unit and its record obligation")
}

fn inputs_for(record: &ChangeReportRecordRow) -> ChangeProjectionInputs {
    let revision = record.project_revision_after.clone();
    ChangeProjectionInputs {
        transaction: ProjectionTransaction {
            transaction_id: record.transaction_id.clone(),
            project_revision_before: record.project_revision_before.clone(),
            project_revision_after: revision.clone(),
            requirement_ids: vec!["req-1".into()],
            cause_type: ChangeCauseType::Requirement,
            cause_id: "req-1".into(),
            changed: vec!["added HomeScreen".into()],
            files: vec!["src/main/java/app/HomeScreen.kt".into()],
        },
        impact: Some(ProjectionImpact {
            project_revision: revision.clone(),
            runtime_effects: vec!["screen:home".into()],
            invalidated_assets: vec!["asset:launcher-icon".into()],
            invalidated_toolchain: vec!["toolchain:gradle".into()],
            invalidated_integrations: vec!["integration:notes-api".into()],
        }),
        validation: Some(ProjectionValidation {
            project_revision: revision.clone(),
            tests_affected: vec!["HomeScreenTest".into()],
            tests_run: vec!["HomeScreenTest".into()],
            verified: vec!["HomeScreenTest:PASSED".into()],
            unresolved_issues: Vec::new(),
        }),
        preview: Some(ProjectionPreview {
            project_revision: revision.clone(),
            preview_affected: vec!["preview:home".into()],
        }),
        evidence: Some(ProjectionEvidence {
            project_revision: revision.clone(),
            evidence_invalidated: vec!["ev-1".into()],
            evidence_retained: vec!["ev-2".into()],
        }),
        recovery: None,
        report_id: format!("report:{}:v1", record.transaction_id),
        generated_at: NOW.into(),
        projection_version: 1,
    }
}

fn project_json(inputs: &ChangeProjectionInputs) -> String {
    match ChangeIntelligenceProjector::new().project(inputs) {
        ProjectionOutcome::Complete(report) => serde_json::to_string(&report).expect("report json"),
        other => panic!("expected a complete projection, got {other:?}"),
    }
}

fn stored_report(record: &ChangeReportRecordRow) -> ChangeImpactReport {
    serde_json::from_str(record.report_json.as_deref().expect("report json")).expect("report")
}

fn committed_and_completed(
    ledger: &Ledger,
    transaction: &str,
    project: &str,
    before: &str,
    after: &str,
) -> ChangeReportRecordRow {
    let record = commit(ledger, &unit(transaction, project, before, after));
    let json = project_json(&inputs_for(&record));
    ledger
        .complete_change_report(transaction, &json, LATER)
        .expect("complete report")
}

/// A. Complete report produced for every committed `ConstructionTransaction`
/// (`MutationReportUnit = committed ConstructionTransaction`).
#[test]
fn item_a_every_committed_transaction_produces_exactly_one_report() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let first = commit(&ledger, &unit("tx-1", "project-a", "rev-0", "rev-1"));
    let second = commit(&ledger, &unit("tx-2", "project-a", "rev-1", "rev-2"));

    // The obligation is written with the commit: INCOMPLETE, no report yet.
    for record in [&first, &second] {
        assert_eq!(record.status, CHANGE_REPORT_STATUS_INCOMPLETE);
        assert!(record.report_json.is_none());
        assert!(!record.supports_completion());
        assert!(record.is_mutable());
        assert_eq!(record.record_id, default_record_id(&record.transaction_id));
    }

    let json = project_json(&inputs_for(&first));
    let completed = ledger
        .complete_change_report("tx-1", &json, LATER)
        .expect("complete");
    assert_eq!(completed.status, CHANGE_REPORT_STATUS_COMPLETE);
    assert!(completed.supports_completion());
    assert!(!completed.is_mutable());
    let report = stored_report(&completed);
    assert_eq!(report.transaction_id, completed.transaction_id);
    assert_eq!(
        report.project_revision_after,
        completed.project_revision_after
    );
    assert!(report.is_valid());
    assert_eq!(report.projection_status.as_str(), "COMPLETE");

    // Exactly one record per transaction: a second record is rejected at write.
    let duplicate = ledger.commit_change_report_unit(
        &unit("tx-1", "project-a", "rev-0", "rev-1"),
        "change-report:tx-1-second",
        NOW,
    );
    match duplicate {
        Err(ChangeIntelligenceStoreError::DuplicateTransactionRecord(transaction)) => {
            assert_eq!(transaction, "tx-1");
        }
        other => panic!("expected duplicate refusal, got {other:?}"),
    }

    // Reports are revision-addressable: each revision carries its own record.
    let at_rev_1 = ledger
        .change_report_records_for_revision("project-a", "rev-1")
        .expect("rev-1 history");
    assert_eq!(at_rev_1.len(), 1);
    assert_eq!(at_rev_1[0].transaction_id, "tx-1");
    assert_eq!(at_rev_1[0].status, CHANGE_REPORT_STATUS_COMPLETE);
    let at_rev_2 = ledger
        .change_report_records_for_revision("project-a", "rev-2")
        .expect("rev-2 history");
    assert_eq!(at_rev_2.len(), 1);
    assert_eq!(at_rev_2[0].transaction_id, "tx-2");
    assert_eq!(at_rev_2[0].status, CHANGE_REPORT_STATUS_INCOMPLETE);
}

/// B. Actual changed files and causal requirement/goal provenance.
#[test]
fn item_b_the_report_names_the_actual_files_and_the_causal_source() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let record = commit(&ledger, &unit("tx-1", "project-a", "rev-0", "rev-1"));

    let mut inputs = inputs_for(&record);
    inputs.transaction.files = vec![
        "app/src/main/HomeScreen.kt".into(),
        "app/src/main/res/values/strings.xml".into(),
    ];
    inputs.transaction.changed = vec!["added HomeScreen and its strings".into()];
    inputs.transaction.requirement_ids = vec!["req-home".into()];
    inputs.transaction.cause_type = ChangeCauseType::Requirement;
    inputs.transaction.cause_id = "req-home".into();
    let json = project_json(&inputs);
    let completed = ledger
        .complete_change_report("tx-1", &json, LATER)
        .expect("complete");
    let report = stored_report(&completed);
    assert_eq!(
        report.files,
        vec![
            "app/src/main/HomeScreen.kt",
            "app/src/main/res/values/strings.xml"
        ]
    );
    assert_eq!(report.changed, vec!["added HomeScreen and its strings"]);
    assert_eq!(report.cause_type, ChangeCauseType::Requirement);
    assert_eq!(report.cause_id, "req-home");
    assert_eq!(
        report.why,
        ChangeImpactReport::why_for(ChangeCauseType::Requirement, "req-home")
    );
    assert_eq!(report.requirement_ids, vec!["req-home"]);

    // `why` is a projection of the typed cause, so a goal-caused mutation
    // renders the goal cause rather than free prose.
    let mut goal = inputs_for(&record);
    goal.transaction.cause_type = ChangeCauseType::Goal;
    goal.transaction.cause_id = "goal-notes".into();
    let report = ChangeIntelligenceProjector::new()
        .project(&goal)
        .report()
        .cloned()
        .expect("report");
    assert_eq!(
        report.why,
        ChangeImpactReport::why_for(ChangeCauseType::Goal, "goal-notes")
    );
    assert_eq!(report.cause_type, ChangeCauseType::Goal);
}

/// C. Runtime impact, affected tests, and preview impact.
#[test]
fn item_c_the_report_carries_runtime_test_and_preview_impact() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let completed = committed_and_completed(&ledger, "tx-1", "project-a", "rev-0", "rev-1");
    let report = stored_report(&completed);
    assert_eq!(report.runtime_effects, vec!["screen:home"]);
    assert_eq!(report.tests_affected, vec!["HomeScreenTest"]);
    assert_eq!(report.preview_affected, vec!["preview:home"]);
}

/// D. Evidence invalidation and retention.
#[test]
fn item_d_evidence_invalidation_and_retention_are_both_recorded() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let completed = committed_and_completed(&ledger, "tx-1", "project-a", "rev-0", "rev-1");
    let report = stored_report(&completed);
    assert_eq!(report.evidence_invalidated, vec!["ev-1"]);
    assert_eq!(report.evidence_retained, vec!["ev-2"]);
    for retained in &report.evidence_retained {
        assert!(!report.evidence_invalidated.contains(retained));
    }
}

/// E. Authoritative verification summary.
#[test]
fn item_e_the_verification_summary_is_authoritative() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let completed = committed_and_completed(&ledger, "tx-1", "project-a", "rev-0", "rev-1");
    let report = stored_report(&completed);
    assert_eq!(report.verified, vec!["HomeScreenTest:PASSED"]);
    assert_eq!(report.tests_run, vec!["HomeScreenTest"]);
    assert!(report.unresolved_issues.is_empty());
    assert_eq!(report.projection_status.as_str(), "COMPLETE");
}

/// F. Negative cases and authority-boundary violations: the projector is
/// read-only, `RecoveryAuthority` is the sole source of recovery actions, and
/// the projector cannot fabricate fields or mutate state.
#[test]
fn item_f_the_projector_is_read_only_and_cannot_fabricate_or_mutate() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let record = commit(&ledger, &unit("tx-1", "project-a", "rev-0", "rev-1"));
    let projector = ChangeIntelligenceProjector::new();

    // Projection writes nothing: the durable record is untouched.
    let before = ledger
        .change_report_record("tx-1")
        .expect("record")
        .expect("present");
    let outcome = projector.project(&inputs_for(&record));
    assert!(matches!(outcome, ProjectionOutcome::Complete(_)));
    let after = ledger
        .change_report_record("tx-1")
        .expect("record")
        .expect("present");
    assert_eq!(before, after);
    assert_eq!(after.status, CHANGE_REPORT_STATUS_INCOMPLETE);
    assert!(after.report_json.is_none());

    // With no RecoveryAuthority input the report carries no recovery action.
    let report = outcome.report().expect("report");
    assert!(report.recovery_actions.is_empty());
    // Recovery actions appear only when RecoveryAuthority supplies them.
    let mut with_recovery = inputs_for(&record);
    with_recovery.recovery = Some(ProjectionRecovery {
        recovery_actions: vec!["re-run-build".into()],
    });
    let report = projector.project(&with_recovery);
    assert_eq!(
        report.report().expect("report").recovery_actions,
        vec!["re-run-build"]
    );

    // Missing inputs never fabricate a field: they yield a typed gap and no
    // report at all.
    let mut missing = inputs_for(&record);
    missing.validation = None;
    match projector.project(&missing) {
        ProjectionOutcome::Incomplete(failure) => {
            assert_eq!(
                failure.gaps,
                vec![ProjectionGap::UnavailableValidationResults]
            );
        }
        other => panic!("expected a typed incomplete gap, got {other:?}"),
    }

    // The projector exposes all seven invalidation categories (TA §87.3).
    let invalidation = projector.invalidation(&inputs_for(&record));
    assert_eq!(ChangeInvalidationProjection::CATEGORIES.len(), 7);
    for category in ChangeInvalidationProjection::CATEGORIES {
        assert!(
            !invalidation.category(category).expect(category).is_empty(),
            "{category} invalidation is exposed"
        );
    }
}

/// G. Stale revision and inconsistent-source rejection.
#[test]
fn item_g_stale_revision_state_is_rejected_rather_than_reported() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let record = commit(&ledger, &unit("tx-1", "project-a", "rev-0", "rev-1"));
    let projector = ChangeIntelligenceProjector::new();

    let mut stale_preview = inputs_for(&record);
    stale_preview
        .preview
        .as_mut()
        .expect("preview")
        .project_revision = "rev-0".into();
    match projector.project(&stale_preview) {
        ProjectionOutcome::Unresolved(failure) => {
            assert!(
                failure
                    .gaps
                    .contains(&ProjectionGap::PreviewIdentityMismatch)
            );
            let marked = ledger
                .mark_change_report_unresolved("tx-1", &failure.diagnostics(), LATER)
                .expect("unresolved");
            assert_eq!(marked.status, CHANGE_REPORT_STATUS_UNRESOLVED);
            assert!(!marked.supports_completion());
            assert!(marked.report_json.is_none());
            assert_eq!(
                marked.failure_diagnostics.as_deref(),
                Some("PROJECTION_GAP:PREVIEW_IDENTITY_MISMATCH")
            );
        }
        other => panic!("expected unresolved stale preview, got {other:?}"),
    }
    // An UNRESOLVED record can never be completed afterwards.
    let fresh = inputs_for(&record);
    match ledger.complete_change_report("tx-1", &project_json(&fresh), LATER) {
        Err(ChangeIntelligenceStoreError::InvalidStatusTransition { status, .. }) => {
            assert_eq!(status, CHANGE_REPORT_STATUS_UNRESOLVED);
        }
        other => panic!("expected an invalid transition, got {other:?}"),
    }

    // Stale impact analysis and stale evidence state are rejected the same way.
    let second = commit(&ledger, &unit("tx-2", "project-a", "rev-1", "rev-2"));
    let mut stale_impact = inputs_for(&second);
    stale_impact
        .impact
        .as_mut()
        .expect("impact")
        .project_revision = "rev-1".into();
    match projector.project(&stale_impact) {
        ProjectionOutcome::Unresolved(failure) => {
            assert_eq!(
                failure.gaps,
                vec![ProjectionGap::InconsistentRevisionIdentity]
            );
        }
        other => panic!("expected unresolved stale impact, got {other:?}"),
    }

    let third = commit(&ledger, &unit("tx-3", "project-a", "rev-2", "rev-3"));
    let mut stale_evidence = inputs_for(&third);
    stale_evidence
        .evidence
        .as_mut()
        .expect("evidence")
        .project_revision = "rev-2".into();
    match projector.project(&stale_evidence) {
        ProjectionOutcome::Unresolved(failure) => {
            let marked = ledger
                .mark_change_report_unresolved("tx-3", &failure.diagnostics(), LATER)
                .expect("unresolved");
            assert_eq!(marked.status, CHANGE_REPORT_STATUS_UNRESOLVED);
            assert_eq!(
                marked.failure_diagnostics.as_deref(),
                Some("PROJECTION_GAP:EVIDENCE_STATE_DISAGREEMENT")
            );
        }
        other => panic!("expected unresolved stale evidence, got {other:?}"),
    }
}

/// H. Restart persistence and revision addressability.
#[test]
fn item_h_reports_survive_restart_and_stay_revision_addressable() {
    let path = temp_db("item-h");
    let json;
    {
        let ledger = Ledger::open(&path).expect("ledger");
        let record = commit(&ledger, &unit("tx-1", "project-a", "rev-0", "rev-1"));
        json = project_json(&inputs_for(&record));
        ledger
            .complete_change_report("tx-1", &json, LATER)
            .expect("complete");
    }

    let reopened = Ledger::open(&path).expect("reopened ledger");
    let record = reopened
        .change_report_record("tx-1")
        .expect("record")
        .expect("present after restart");
    assert_eq!(record.status, CHANGE_REPORT_STATUS_COMPLETE);
    assert_eq!(record.report_json.as_deref(), Some(json.as_str()));
    assert!(record.supports_completion());
    assert_eq!(record.project_revision_after, "rev-1");
    let report = stored_report(&record);
    assert_eq!(report.transaction_id, "tx-1");
    assert_eq!(report.project_revision_after, "rev-1");

    // The report stays addressable through the project revision history.
    let by_revision = reopened
        .change_report_records_for_revision("project-a", "rev-1")
        .expect("revision history");
    assert_eq!(by_revision.len(), 1);
    assert_eq!(by_revision[0].transaction_id, "tx-1");
    assert_eq!(by_revision[0].status, CHANGE_REPORT_STATUS_COMPLETE);

    let unit = reopened
        .committed_change_unit("tx-1")
        .expect("unit")
        .expect("committed unit survives restart");
    assert_eq!(unit.project_revision_after, "rev-1");
    let _ = std::fs::remove_file(&path);
}

/// I. The recommended next step remains advisory.
#[test]
fn item_i_the_recommended_next_step_is_advisory_only() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let record = commit(&ledger, &unit("tx-1", "project-a", "rev-0", "rev-1"));
    let json = project_json(&inputs_for(&record));
    let completed = ledger
        .complete_change_report("tx-1", &json, LATER)
        .expect("complete");
    let report = stored_report(&completed);

    assert_eq!(
        report.recommended_next_step.as_deref(),
        Some("re-verify the evidence invalidated by this mutation")
    );
    assert_eq!(
        report.recommendation_source.as_deref(),
        Some("ChangeIntelligenceProjector")
    );
    assert_eq!(
        report.recommendation_basis.as_deref(),
        Some("evidenceInvalidated:1")
    );
    // It names the authority that must act on it; it claims nothing itself.
    assert_eq!(
        report.required_authority.as_deref(),
        Some("EvidenceAuthority")
    );

    // Whether work may be called complete is decided by the authoritative
    // record state, never by the advisory recommendation.
    let mut undecided = ChangeReportRecord::new(default_record_id("tx-1"), "tx-1", "rev-1", NOW);
    assert!(!undecided.supports_completion());
    undecided
        .complete(report, LATER)
        .expect("INCOMPLETE -> COMPLETE");
    assert!(undecided.supports_completion());
}

/// J. Projector failure and recovery lifecycle (steps 1–6).
#[test]
fn item_j_projector_failure_keeps_the_commit_and_recovery_reconstructs_the_report() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let projector = ChangeIntelligenceProjector::new();

    // 1. commit succeeds
    let record = commit(&ledger, &unit("tx-1", "project-a", "rev-0", "rev-1"));

    // 2. report projection fails: validation results are unavailable
    let mut broken = inputs_for(&record);
    broken.validation = None;
    let failure = match projector.project(&broken) {
        ProjectionOutcome::Incomplete(failure) => failure,
        other => panic!("expected a typed incomplete projection, got {other:?}"),
    };
    let annotated = ledger
        .annotate_incomplete_change_report("tx-1", &failure.diagnostics(), LATER)
        .expect("record projector failure");

    // 3. an INCOMPLETE record exists with failure diagnostics and no report
    assert_eq!(annotated.status, CHANGE_REPORT_STATUS_INCOMPLETE);
    assert!(annotated.report_json.is_none());
    assert_eq!(
        annotated.failure_diagnostics.as_deref(),
        Some("PROJECTION_GAP:UNAVAILABLE_VALIDATION_RESULTS")
    );
    assert!(!annotated.supports_completion());

    // 4. the parent transaction remains committed
    let parent = ledger
        .committed_change_unit("tx-1")
        .expect("unit")
        .expect("committed parent survives the projector failure");
    assert_eq!(parent.transaction_id, "tx-1");
    assert_eq!(parent.project_revision_after, "rev-1");

    // 5. RecoveryAuthority schedules reconstruction and recovery completes it
    let authority = RecoveryAuthority::new(&ledger);
    let jobs = authority
        .schedule_change_intelligence_recovery("project-a", LATER)
        .expect("recovery jobs");
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].transaction_id, "tx-1");
    assert_eq!(jobs[0].job_id, "change-recovery:tx-1");
    assert_eq!(jobs[0].reason, ChangeRecoveryReason::IncompleteReport);

    let json = project_json(&inputs_for(&record));
    let completed = ledger
        .complete_change_report("tx-1", &json, LATER)
        .expect("recovered report");
    assert_eq!(completed.status, CHANGE_REPORT_STATUS_COMPLETE);
    assert!(completed.supports_completion());
    assert!(completed.failure_diagnostics.is_none());

    // 6. the COMPLETE report is immutable
    assert!(matches!(
        ledger.complete_change_report("tx-1", &json, LATER),
        Err(ChangeIntelligenceStoreError::ImmutableCompleteReport(_))
    ));
    assert!(matches!(
        ledger.mark_change_report_unresolved("tx-1", "late failure", LATER),
        Err(ChangeIntelligenceStoreError::ImmutableCompleteReport(_))
    ));
    assert!(matches!(
        ledger.annotate_incomplete_change_report("tx-1", "late failure", LATER),
        Err(ChangeIntelligenceStoreError::ImmutableCompleteReport(_))
    ));
    // A repeated recovery scan no longer offers a job for the complete record.
    let jobs = authority
        .schedule_change_intelligence_recovery("project-a", LATER)
        .expect("rescan");
    assert!(jobs.is_empty());
}

/// K. Invalid status transition rejection: `COMPLETE → INCOMPLETE` and
/// `COMPLETE → modified` are rejected.
#[test]
fn item_k_invalid_status_transitions_are_rejected() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let record = commit(&ledger, &unit("tx-1", "project-a", "rev-0", "rev-1"));
    let json = project_json(&inputs_for(&record));
    ledger
        .complete_change_report("tx-1", &json, LATER)
        .expect("complete");

    // A modified projection of the same transaction must not rewrite the
    // COMPLETE report.
    let mut modified_inputs = inputs_for(&record);
    modified_inputs.transaction.changed = vec!["an invented change".into()];
    modified_inputs.projection_version = 2;
    let modified = project_json(&modified_inputs);
    assert_ne!(modified, json);
    match ledger.complete_change_report("tx-1", &modified, LATER) {
        Err(ChangeIntelligenceStoreError::ImmutableCompleteReport(transaction)) => {
            assert_eq!(transaction, "tx-1");
        }
        other => panic!("expected an immutability refusal, got {other:?}"),
    }
    // COMPLETE -> UNRESOLVED is rejected.
    assert!(matches!(
        ledger.mark_change_report_unresolved("tx-1", "inconsistent", LATER),
        Err(ChangeIntelligenceStoreError::ImmutableCompleteReport(_))
    ));
    // So is any annotation of the complete record.
    assert!(matches!(
        ledger.annotate_incomplete_change_report("tx-1", "inconsistent", LATER),
        Err(ChangeIntelligenceStoreError::ImmutableCompleteReport(_))
    ));

    let unchanged = ledger
        .change_report_record("tx-1")
        .expect("record")
        .expect("present");
    assert_eq!(unchanged.status, CHANGE_REPORT_STATUS_COMPLETE);
    assert_eq!(unchanged.report_json.as_deref(), Some(json.as_str()));
    assert_eq!(unchanged.updated_at, LATER);

    // UNRESOLVED cannot become COMPLETE on another record either.
    let other = commit(&ledger, &unit("tx-2", "project-a", "rev-1", "rev-2"));
    ledger
        .mark_change_report_unresolved("tx-2", "PROJECTION_GAP:EVIDENCE_STATE_DISAGREEMENT", LATER)
        .expect("unresolved");
    let json_two = project_json(&inputs_for(&other));
    assert!(matches!(
        ledger.complete_change_report("tx-2", &json_two, LATER),
        Err(ChangeIntelligenceStoreError::InvalidStatusTransition { .. })
    ));
}

/// L. A crash immediately after the parent commit and before projection:
/// after restart exactly one `ChangeReportRecord` exists for the transaction
/// with status `INCOMPLETE`, recovery reconstructs it, and a repeated recovery
/// scan creates no duplicate record.
#[test]
fn item_l_a_crash_before_projection_leaves_one_incomplete_record_and_recovery_is_idempotent() {
    let path = temp_db("item-l");
    let json;
    {
        let ledger = Ledger::open(&path).expect("ledger");
        let record = commit(&ledger, &unit("tx-1", "project-a", "rev-0", "rev-1"));
        json = project_json(&inputs_for(&record));
        // Crash here: the ledger is dropped before any projection runs.
    }

    let ledger = Ledger::open(&path).expect("reopened ledger");
    let records = ledger
        .change_report_records_for_revision("project-a", "rev-1")
        .expect("revision history");
    assert_eq!(records.len(), 1, "exactly one record after the crash");
    assert_eq!(records[0].status, CHANGE_REPORT_STATUS_INCOMPLETE);
    assert!(records[0].report_json.is_none());

    // The recovery scan finds the incomplete record and is safe to repeat.
    let authority = RecoveryAuthority::new(&ledger);
    let first = authority
        .schedule_change_intelligence_recovery("project-a", LATER)
        .expect("recovery scan");
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].reason, ChangeRecoveryReason::IncompleteReport);
    let again = authority
        .schedule_change_intelligence_recovery("project-a", LATER)
        .expect("repeated recovery scan");
    assert_eq!(again.len(), 1);
    assert_eq!(
        ledger
            .change_report_records_for_revision("project-a", "rev-1")
            .expect("revision history")
            .len(),
        1,
        "a repeated scan creates no duplicate record"
    );

    // A committed transaction whose record obligation was lost (legacy or
    // damaged ledger) gets exactly one INCOMPLETE record from the scan.
    {
        let connection = rusqlite::Connection::open(&path).expect("sqlite");
        connection
            .execute(
                "DELETE FROM change_report_records WHERE transaction_id = ?1",
                rusqlite::params!["tx-1"],
            )
            .expect("simulate a lost record obligation");
    }
    assert_eq!(
        ledger
            .committed_change_units_without_record("project-a")
            .expect("scan for missing obligations")
            .len(),
        1
    );
    let repair = authority
        .schedule_change_intelligence_recovery("project-a", LATER)
        .expect("repair scan");
    assert_eq!(repair.len(), 1);
    assert_eq!(repair[0].reason, ChangeRecoveryReason::MissingObligation);
    let repaired = ledger
        .change_report_record("tx-1")
        .expect("record")
        .expect("recreated obligation");
    assert_eq!(repaired.status, CHANGE_REPORT_STATUS_INCOMPLETE);
    assert_eq!(repaired.record_id, default_record_id("tx-1"));
    // The repeated scan creates no second record.
    let repeat = authority
        .schedule_change_intelligence_recovery("project-a", LATER)
        .expect("repeat after repair");
    assert_eq!(repeat.len(), 1);
    assert_eq!(repeat[0].reason, ChangeRecoveryReason::IncompleteReport);
    assert_eq!(
        ledger
            .change_report_records_for_revision("project-a", "rev-1")
            .expect("revision history")
            .len(),
        1
    );

    // Recovery reconstructs the report from the durable transaction.
    let completed = ledger
        .complete_change_report("tx-1", &json, LATER)
        .expect("reconstructed report");
    assert_eq!(completed.status, CHANGE_REPORT_STATUS_COMPLETE);
    assert!(completed.supports_completion());
    let _ = std::fs::remove_file(&path);
}

/// M. The no-op commit boundary (ADR-251), at the change-intelligence boundary.
///
/// GAP: ADR-251 clauses 4–6 (the committed-transaction event emitted
/// atomically with the commit, `Project.currentRevision` resolving to the
/// event's `projectRevisionAfter`, and tip reconstruction after compaction or
/// restart) belong to `ConstructionTransactionManager`, which is not
/// implemented in this tree — `crates/nirman-supervisor/src/conversation_commands.rs:27-35`
/// records the same absence. What this milestone owns is proved here: the
/// witness-set equality no-op mints no revision and no record obligation, a
/// lock/dependency-only mutation does commit and mints exactly one revision,
/// and another project's committed transaction never contributes to this
/// project's history.
#[test]
fn item_m_the_no_op_commit_boundary_and_project_scoped_history() {
    let ledger = Ledger::open_in_memory().expect("ledger");

    // Clauses 7–8: a mutation whose committed witness set equals its base
    // terminates without commit, mints no revision, and creates no record
    // obligation.
    match ledger.commit_change_report_unit(
        &unit("tx-noop", "project-a", "rev-1", "rev-1"),
        &default_record_id("tx-noop"),
        NOW,
    ) {
        Err(ChangeIntelligenceStoreError::NoOpCommitNotReported(transaction)) => {
            assert_eq!(transaction, "tx-noop");
        }
        other => panic!("expected the ADR-251 no-op refusal, got {other:?}"),
    }
    assert!(
        ledger
            .change_report_record("tx-noop")
            .expect("record lookup")
            .is_none()
    );
    assert!(
        ledger
            .committed_change_unit("tx-noop")
            .expect("unit lookup")
            .is_none()
    );

    // Clause 9: a unit whose only change is the toolchain lock or dependency
    // snapshot has a nonzero witness delta, commits, and mints exactly one
    // revision.
    let mut lock_only = unit("tx-lock", "project-a", "rev-0", "rev-1");
    lock_only.changed = vec!["toolchain lock and dependency snapshot updated".into()];
    lock_only.files = vec!["gradle.lockfile".into(), "dependency-snapshot.json".into()];
    let record = commit(&ledger, &lock_only);
    assert_eq!(record.project_revision_after, "rev-1");
    assert_eq!(record.status, CHANGE_REPORT_STATUS_INCOMPLETE);
    let minted = ledger
        .change_report_records_for_revision("project-a", "rev-1")
        .expect("revision history");
    assert_eq!(
        minted.len(),
        1,
        "exactly one revision and one record minted"
    );
    assert_eq!(minted[0].transaction_id, "tx-lock");
    let mut lock_inputs = inputs_for(&record);
    lock_inputs.transaction.changed = lock_only.changed.clone();
    lock_inputs.transaction.files = lock_only.files.clone();
    let report = ChangeIntelligenceProjector::new()
        .project(&lock_inputs)
        .report()
        .cloned()
        .expect("the lock-only commit projects a report");
    assert_eq!(
        report.files,
        vec!["gradle.lockfile", "dependency-snapshot.json"]
    );
    assert!(report.is_valid());

    // Clause 12: a committed transaction of another project never contributes
    // to this project's history.
    let other = commit(&ledger, &unit("tx-b", "project-b", "rev-0", "rev-1"));
    assert_eq!(other.project_id, "project-b");
    assert!(
        ledger
            .committed_change_units_for_project("project-a")
            .expect("project-a units")
            .iter()
            .all(|candidate| candidate.transaction_id != "tx-b")
    );
    assert!(
        ledger
            .change_report_records_for_revision("project-a", "rev-1")
            .expect("project-a rev-1")
            .iter()
            .all(|candidate| candidate.transaction_id != "tx-b")
    );
    assert!(
        ledger
            .change_report_records_for_revision("project-b", "rev-1")
            .expect("project-b rev-1")
            .iter()
            .any(|candidate| candidate.transaction_id == "tx-b")
    );
}

/// N. Requirement-revision invalidation: the projector exposes the
/// authoritative invalidation categories (TA §87.3).
///
/// GAP: the requirement-revision invalidation matrix (TA §44.3.3.1) and the
/// `RequirementDelta` → `ChangeIntelligenceEngine` → impact-graph propagation
/// that invalidates dependent tests, evidence, preview, and artifacts is not
/// implemented in this tree, so TEST-CHANGE-001 cannot prove that
/// propagation. What it proves is the invalidation projection this contract
/// owns: every category is carried from its owning authority, never invented.
#[test]
fn item_n_invalidation_projection_exposes_the_authoritative_categories() {
    let ledger = Ledger::open_in_memory().expect("ledger");
    let record = commit(&ledger, &unit("tx-1", "project-a", "rev-0", "rev-1"));
    let inputs = inputs_for(&record);
    let projector = ChangeIntelligenceProjector::new();
    let invalidation = projector.invalidation(&inputs);
    assert_eq!(invalidation.source, vec!["src/main/java/app/HomeScreen.kt"]);
    assert_eq!(invalidation.asset, vec!["asset:launcher-icon"]);
    assert_eq!(invalidation.toolchain, vec!["toolchain:gradle"]);
    assert_eq!(invalidation.preview, vec!["preview:home"]);
    assert_eq!(invalidation.test, vec!["HomeScreenTest"]);
    assert_eq!(invalidation.integration, vec!["integration:notes-api"]);
    assert_eq!(invalidation.evidence, vec!["ev-1"]);

    let json = project_json(&inputs);
    let completed = ledger
        .complete_change_report("tx-1", &json, LATER)
        .expect("complete");
    let report = stored_report(&completed);
    assert_eq!(report.preview_affected, invalidation.preview);
    assert_eq!(report.tests_affected, invalidation.test);
    assert_eq!(report.evidence_invalidated, invalidation.evidence);
}
