//! End-to-end assembly behavior through the public `nirman-context` API.

use nirman_context::{
    AssemblyRequest, AttentionBudget, CONTEXT_PACKAGE_FIELDS, ContextItemKind, ContextItemRef,
    ContextOrchestrator, ContextRole, DeclaredContextCapacity, EssentialRole, Fidelity,
    FidelityContent, InMemoryMemoryStore, MemoryClass, MemoryOrigin, MemoryProposal,
    MemoryProvenance, MemoryQuery, MemoryRecord, MemoryScope, MemoryStore, MemoryWriteOutcome,
    MemoryWriter, PlacementBlock, Premise, Provenance, ProvenanceSource, RecallProbe, Redaction,
    RedactionReason, RevisionBinding, RuntimeImprovementQuery, RuntimeImprovementStore,
    SelectionReason,
};

fn binding() -> RevisionBinding {
    RevisionBinding::new("ctx-1", "cr-1", "gr-1", "pr-1", "proj-1", "er-1", "ws-1")
}

fn item(id: &str, body: &str) -> ContextItemRef {
    ContextItemRef::new(id, ContextItemKind::Symbol, FidelityContent::exact(body))
        .with_provenance(Provenance::new(
            ProvenanceSource::ToolObservation,
            format!("event-{id}"),
            "proj-1",
            format!("hash-{id}"),
        ))
        .with_project_revision("proj-1")
}

#[test]
fn canonical_field_list_matches_nirman_schemas() {
    let schemas = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../nirman-schemas.md"
    ))
    .expect("the canonical schema document is in the repository root");
    let heading = schemas
        .find("### 1.16 ContextPackage")
        .expect("ContextPackage has an owning schema section");
    let fence_start = schemas[heading..]
        .find("```text")
        .expect("the schema block is fenced")
        + heading
        + "```text".len();
    let fence_end = schemas[fence_start..]
        .find("```")
        .expect("the schema block is closed")
        + fence_start;
    let block = &schemas[fence_start..fence_end];
    let names: Vec<&str> = block
        .lines()
        .filter_map(|line| line.trim().strip_prefix("- "))
        .collect();
    assert_eq!(names, CONTEXT_PACKAGE_FIELDS);
}

#[test]
fn assembly_is_deterministic_and_order_independent() {
    let orchestrator = ContextOrchestrator::new();
    let forward = orchestrator
        .assemble(AssemblyRequest::new(
            binding(),
            vec![item("a", "pub fn a() {}"), item("b", "pub fn b() {}")],
        ))
        .unwrap();
    let reversed = orchestrator
        .assemble(AssemblyRequest::new(
            binding(),
            vec![item("b", "pub fn b() {}"), item("a", "pub fn a() {}")],
        ))
        .unwrap();
    assert_eq!(forward, reversed);
    assert_eq!(forward.integrity_hash, reversed.integrity_hash);
    assert!(forward.integrity_is_valid());
}

#[test]
fn fidelity_map_records_the_delivered_level() {
    let content = FidelityContent::exact("pub struct S {\n    field: u32,\n}\n")
        .with_summary("S is a struct");
    let item = ContextItemRef::new("a", ContextItemKind::Symbol, content)
        .with_provenance(Provenance::new(
            ProvenanceSource::Ledger,
            "e",
            "proj-1",
            "h",
        ))
        .with_project_revision("proj-1");
    let package = ContextOrchestrator::new()
        .assemble(AssemblyRequest::new(binding(), vec![item]))
        .unwrap();
    assert_eq!(package.fidelity_map[0].fidelity, Fidelity::Exact);
    assert_eq!(
        package.active_items[0].content,
        "pub struct S {\n    field: u32,\n}\n"
    );
    assert!(package.summaries.is_empty());
}

#[test]
fn capacity_fit_keeps_mutation_targets_and_interfaces_exact() {
    let body = "pub fn target(x: Widget) -> Result { x.run(); }\n";
    let mutation = item("mutate", body).with_essential_role(EssentialRole::MutationTarget);
    let interface = item("iface", body).with_essential_role(EssentialRole::Interface);
    let support = item("support", body).with_role(ContextRole::Supporting);
    let history = item("history", body).with_role(ContextRole::Historical);
    let package = ContextOrchestrator::new()
        .assemble(
            AssemblyRequest::new(binding(), vec![mutation, interface, support, history])
                .with_capacity(DeclaredContextCapacity::new(1)),
        )
        .unwrap();
    for id in ["mutate", "iface"] {
        let item = package
            .all_items()
            .find(|item| item.item_id == id)
            .expect("essential item survives");
        assert_eq!(item.fidelity, Fidelity::Exact);
    }
    assert!(package.capacity_allocation.exceeded);
    assert!(package.integrity_is_valid());
}

#[test]
fn capacity_fit_reduces_non_essential_items_before_omitting() {
    let body = "pub fn f() { a(); b(); c(); }\n";
    let support = item("support", body).with_role(ContextRole::Supporting);
    let package = ContextOrchestrator::new()
        .assemble(
            AssemblyRequest::new(binding(), vec![support])
                .with_capacity(DeclaredContextCapacity::new(1)),
        )
        .unwrap();
    assert!(!package.capacity_allocation.reductions.is_empty());
    assert!(package.integrity_is_valid());
}

#[test]
fn integrity_hash_covers_content_beyond_the_item_list() {
    let package = ContextOrchestrator::new()
        .assemble(
            AssemblyRequest::new(binding(), vec![item("a", "pub fn a() {}")])
                .with_redactions(vec![Redaction {
                    item_id: Some("a".into()),
                    reason: RedactionReason::Secret,
                    replacement: "[redacted]".into(),
                }])
                .with_uncertainties(vec!["uncertain".into()]),
        )
        .unwrap();
    assert!(package.integrity_is_valid());

    let mut redaction_removed = package.clone();
    redaction_removed.redactions.clear();
    assert!(!redaction_removed.integrity_is_valid());

    let mut uncertainty_added = package;
    uncertainty_added.uncertainties.push("later doubt".into());
    assert!(!uncertainty_added.integrity_is_valid());
}

#[test]
fn essential_historical_item_is_placed_dense() {
    let historical = item("history", "pub interface I { fun run() }\n")
        .with_role(ContextRole::Historical)
        .with_essential_role(EssentialRole::Interface);
    let package = ContextOrchestrator::new()
        .assemble(AssemblyRequest::new(binding(), vec![historical]))
        .unwrap();
    let placed = package
        .placement_plan
        .entries
        .iter()
        .find(|entry| entry.item_id == "history")
        .expect("the item is placed");
    assert_eq!(placed.block, PlacementBlock::DensePrecision);
}

#[test]
fn excluded_mutation_target_is_refused() {
    let excluded = item("mutate", "pub fn m() {}")
        .with_role(ContextRole::Excluded)
        .with_essential_role(EssentialRole::MutationTarget);
    let error = ContextOrchestrator::new()
        .assemble(AssemblyRequest::new(binding(), vec![excluded]))
        .unwrap_err();
    assert_eq!(error.as_str(), "EXCLUDED_PROTECTED_ITEM");
}

#[test]
fn selection_reason_protected_item_survives_capacity_fit() {
    let body = "pub fn target(x: Widget) -> Result { x.run(); }\n";
    let constraint =
        item("constraint", body).with_selection_reason(SelectionReason::ActiveConstraint);
    let support = item("support", body).with_role(ContextRole::Supporting);
    let package = ContextOrchestrator::new()
        .assemble(
            AssemblyRequest::new(binding(), vec![constraint, support])
                .with_capacity(DeclaredContextCapacity::new(1)),
        )
        .unwrap();
    let constraint = package
        .all_items()
        .find(|item| item.item_id == "constraint")
        .expect("the active constraint survives");
    assert_eq!(constraint.fidelity, Fidelity::Exact);
}

#[test]
fn stale_and_premise_mismatched_inputs_are_refused() {
    let stale = item("a", "x").with_project_revision("proj-0");
    assert_eq!(
        ContextOrchestrator::new()
            .assemble(AssemblyRequest::new(binding(), vec![stale]))
            .unwrap_err()
            .as_str(),
        "STALE_INPUT"
    );
    let mismatch = item("a", "x").with_premise(Premise::new("sym", "proj-0", "sig"));
    assert_eq!(
        ContextOrchestrator::new()
            .assemble(AssemblyRequest::new(binding(), vec![mismatch]))
            .unwrap_err()
            .as_str(),
        "PREMISE_MISMATCH"
    );
}

#[test]
fn every_item_needs_complete_provenance() {
    let no_provenance =
        ContextItemRef::new("a", ContextItemKind::File, FidelityContent::exact("x"))
            .with_project_revision("proj-1");
    assert_eq!(
        ContextOrchestrator::new()
            .assemble(AssemblyRequest::new(binding(), vec![no_provenance]))
            .unwrap_err()
            .as_str(),
        "MISSING_PROVENANCE"
    );
}

#[test]
fn attention_gate_is_satisfied_by_a_passing_probe() {
    let required = item("req", "pub fn r() {}").with_role(ContextRole::Required);
    let request = AssemblyRequest::new(binding(), vec![required])
        .with_attention(AttentionBudget::unprofiled())
        .with_recall_probes(vec![RecallProbe::new("p1", Some("req".into()), true)]);
    let package = ContextOrchestrator::new().assemble(request).unwrap();
    let gate = package.attention_gate();
    assert!(gate.satisfied);
    assert_eq!(gate.covered_by_probe, vec!["req".to_string()]);
}

#[test]
fn memory_boundary_refuses_unvalidated_model_memory() {
    let record = MemoryRecord {
        record_id: "m1".into(),
        project_id: "p1".into(),
        session_id: "s1".into(),
        class: MemoryClass::Fact,
        statement: "model says the build passed".into(),
        source_event_ids: vec!["e1".into()],
        source_revision: "r1".into(),
        confidence: 0.5,
        scope: MemoryScope::Project,
        retention_policy: "project".into(),
        superseded_by: None,
        created_at: "t0".into(),
    };
    let mut store = InMemoryMemoryStore::new();
    let refused = store.write(MemoryProposal {
        record: record.clone(),
        provenance: MemoryProvenance::model_summary(),
    });
    assert_eq!(refused.unwrap_err().as_str(), "UNVALIDATED_MODEL_MEMORY");
    let admitted = store.write(MemoryProposal {
        record,
        provenance: MemoryProvenance::validated(MemoryOrigin::ModelSummary, vec!["e1".into()]),
    });
    assert!(admitted.is_ok());
    let records = store
        .query(&MemoryQuery {
            project_id: "p1".into(),
            ..MemoryQuery::default()
        })
        .unwrap();
    assert_eq!(records.len(), 1);
}

#[test]
fn runtime_improvement_memory_is_separate_from_project_memory() {
    let mut store = InMemoryMemoryStore::new();
    let project = MemoryRecord {
        record_id: "m1".into(),
        project_id: "p1".into(),
        session_id: "s1".into(),
        class: MemoryClass::Fact,
        statement: "the build succeeded".into(),
        source_event_ids: vec!["e1".into()],
        source_revision: "r1".into(),
        confidence: 0.9,
        scope: MemoryScope::Project,
        retention_policy: "project".into(),
        superseded_by: None,
        created_at: "t0".into(),
    };
    store
        .write(MemoryProposal {
            record: project,
            provenance: MemoryProvenance::validated(
                MemoryOrigin::ValidatedEvent,
                vec!["e1".into()],
            ),
        })
        .unwrap();
    let runtime = MemoryRecord {
        record_id: String::new(),
        project_id: String::new(),
        session_id: String::new(),
        class: MemoryClass::Failure,
        statement: "offline cache outlives the sync".into(),
        source_event_ids: Vec::new(),
        source_revision: String::new(),
        confidence: 0.7,
        scope: MemoryScope::RuntimeImprovement,
        retention_policy: "runtime_improvement".into(),
        superseded_by: None,
        created_at: "t0".into(),
    };
    let outcome = store
        .write(MemoryProposal {
            record: runtime,
            provenance: MemoryProvenance::validated(
                MemoryOrigin::ValidatedEvent,
                vec!["e1".into()],
            ),
        })
        .unwrap();
    assert!(matches!(outcome, MemoryWriteOutcome::RuntimeImprovement(_)));
    assert_eq!(
        store
            .query(&MemoryQuery {
                project_id: "p1".into(),
                ..MemoryQuery::default()
            })
            .unwrap()
            .len(),
        1
    );
    let entries = store
        .query_runtime_improvements(&RuntimeImprovementQuery::default())
        .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].signal, "offline cache outlives the sync");
    assert!(!entries[0].signal.contains("p1"));
}
