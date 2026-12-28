//! Validation-coordinator records for M20 (schemas §2.49, §2.51, §2.53,
//! §2.54; technical architecture §58.9, §62.2, §64.5, §65.4).
//!
//! These are the plan, step, run, and divergence field lists the validation
//! coordinator reads and writes. The coordinator, the scenario executor, the
//! evidence authority, and the device-matrix resolver remain the authorities
//! that decide what runs and what counts.

use serde::{Deserialize, Serialize};

token_enum! {
    /// `ScenarioStep.kind` (schema §2.51).
    pub enum ScenarioStepKind {
        /// A UI interaction.
        UiAction => "ui_action",
        /// A system event such as process death or network loss.
        SystemEvent => "system_event",
        /// An explicit wait condition.
        WaitFor => "wait_for",
        /// An assertion.
        Assert => "assert",
        /// A persisted-state probe.
        ProbeState => "probe_state",
    }
}

token_enum! {
    /// `ScenarioStep.result` (schema §2.51).
    pub enum ScenarioStepResult {
        /// The step passed.
        Passed => "passed",
        /// The step failed.
        Failed => "failed",
        /// The step was skipped.
        Skipped => "skipped",
        /// The step errored.
        Error => "error",
    }
}

token_enum! {
    /// `VerificationRun.method` (schema §2.53).
    pub enum VerificationMethod {
        /// Compiler or analyzer diagnostics.
        Diagnostics => "diagnostics",
        /// Lint.
        Lint => "lint",
        /// Incremental compilation.
        IncrementalCompile => "incremental_compile",
        /// Unit tests.
        Unit => "unit",
        /// Scenario execution.
        Scenario => "scenario",
        /// Screenshot comparison.
        Screenshot => "screenshot",
        /// Mutation probing.
        MutationProbe => "mutation_probe",
        /// Property probing.
        PropertyProbe => "property_probe",
        /// Performance measurement.
        Performance => "performance",
    }
}

token_enum! {
    /// `VerificationRun.outcome` (schema §2.53).
    pub enum VerificationOutcome {
        /// The run passed.
        Passed => "passed",
        /// The run failed.
        Failed => "failed",
        /// The run proved nothing.
        Vacuous => "vacuous",
        /// The run did not execute.
        Skipped => "skipped",
    }
}

token_enum! {
    /// `VerificationRun.assertionTiming` (schema §2.53).
    pub enum AssertionTiming {
        /// The assertion was authored before implementation.
        Pre => "pre",
        /// The assertion was authored after implementation.
        PostHoc => "post_hoc",
    }
}

token_enum! {
    /// `ScenarioDivergence.differingAttributes` (schema §2.54).
    pub enum DivergenceAttribute {
        /// API level.
        ApiLevel => "apiLevel",
        /// Screen density.
        Density => "density",
        /// Form factor.
        FormFactor => "formFactor",
        /// ABI.
        Abi => "abi",
        /// Orientation.
        Orientation => "orientation",
        /// Permissions.
        Permissions => "permissions",
        /// Network profile.
        NetworkProfile => "networkProfile",
    }
}

token_enum! {
    /// `ScenarioDivergence.classification` (schema §2.54; BS §59.4).
    pub enum DivergenceClassification {
        /// A cross-profile divergence is a defect.
        Defect => "defect",
        /// An annotation that the failure originates in the device or vendor.
        EnvironmentLimitation => "environment_limitation",
    }
}

/// One `check_bindings` record of a `ValidationPlan` (TA §58.9): a mandatory
/// check bound to exactly one skill-resolution outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidationCheckBinding {
    /// `check_id` field of the record: the mandatory check it binds.
    pub check_id: String,
    /// `skill_id` field of the record: the resolved `SkillPackage.skillId`.
    pub skill_id: Option<String>,
    /// `outcome` field of the record: the canonical `SkillAdmission.decision`
    /// token (`ADMITTED`, `BLOCKED`, `NOT_FOUND`, `NOT_INVOCABLE`,
    /// `NOT_APPLICABLE`).
    pub outcome: String,
    /// `justification` field of the record: recorded for `NOT_APPLICABLE`.
    pub justification: Option<String>,
}

/// The validation plan (schema §2.49; TA §58.9).
///
/// This block spells its fields in snake_case, so the record does too.
/// `check_bindings` entries are JSON-encoded `ValidationCheckBinding` records;
/// `unresolved_mandatory_checks` entries are JSON-encoded records carrying
/// `check_id` and the canonical incomplete `outcome`, or a bare check id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidationPlan {
    /// `plan_id` field of the canonical record.
    pub plan_id: String,
    /// `task_id` field of the canonical record.
    pub task_id: String,
    /// `project_revision` field of the canonical record.
    pub project_revision: String,
    /// `affected_nodes` field of the canonical record.
    pub affected_nodes: Vec<String>,
    /// `required_checks` field of the canonical record.
    pub required_checks: Vec<String>,
    /// `focused_checks` field of the canonical record.
    pub focused_checks: Vec<String>,
    /// `expanded_checks` field of the canonical record.
    pub expanded_checks: Vec<String>,
    /// `risk_score` field of the canonical record.
    pub risk_score: f64,
    /// `device_matrix` field of the canonical record.
    pub device_matrix: Vec<String>,
    /// `resource_reservations` field of the canonical record.
    pub resource_reservations: Vec<String>,
    /// `stop_conditions` field of the canonical record.
    pub stop_conditions: Vec<String>,
    /// `evidence_requirements` field of the canonical record.
    pub evidence_requirements: Vec<String>,
    /// `program` field of the canonical record: the executable program of the
    /// check this plan declares; empty leaves the command to the request.
    #[serde(default)]
    pub program: String,
    /// `args` field of the canonical record: the argument vector passed to
    /// `program`.
    #[serde(default)]
    pub args: Vec<String>,
    /// `expected_outcome` field of the canonical record: `success` (exit zero,
    /// also the empty default) or `failure` (non-zero exit).
    #[serde(default)]
    pub expected_outcome: String,
    /// `owner` field of the canonical record: the authority or task scope that
    /// owns the declared check.
    #[serde(default)]
    pub owner: String,
    /// `check_bindings` field of the canonical record: one
    /// `ValidationCheckBinding` JSON record per mandatory check.
    pub check_bindings: Vec<String>,
    /// `unresolved_mandatory_checks` field of the canonical record: check ids
    /// with no admitted skill, each carrying its canonical incomplete state.
    pub unresolved_mandatory_checks: Vec<String>,
}

impl ValidationPlan {
    /// The plan is validation-complete only when no mandatory check is
    /// outstanding (TA §58.9). The completion evaluator additionally fails
    /// closed on an outstanding check.
    pub fn has_unresolved_mandatory_checks(&self) -> bool {
        !self.unresolved_mandatory_checks.is_empty()
    }

    /// Every mandatory check named by the three check lists.
    pub fn mandatory_check_ids(&self) -> impl Iterator<Item = &str> {
        self.required_checks
            .iter()
            .chain(&self.focused_checks)
            .chain(&self.expanded_checks)
            .map(String::as_str)
    }

    /// Whether the plan names `check_id` in one of its three check lists.
    pub fn declares_check(&self, check_id: &str) -> bool {
        self.mandatory_check_ids().any(|id| id == check_id)
    }

    /// The `check_bindings` record bound to `check_id`, if one exists.
    pub fn check_binding(&self, check_id: &str) -> Option<ValidationCheckBinding> {
        self.check_bindings.iter().find_map(|entry| {
            let binding: ValidationCheckBinding = serde_json::from_str(entry).ok()?;
            (binding.check_id == check_id).then_some(binding)
        })
    }

    /// Whether `check_id` is listed among the plan's unresolved mandatory checks.
    pub fn is_check_unresolved(&self, check_id: &str) -> bool {
        self.unresolved_mandatory_checks.iter().any(|entry| {
            match serde_json::from_str::<serde_json::Value>(entry) {
                Ok(value) => value
                    .get("check_id")
                    .and_then(serde_json::Value::as_str)
                    .map(|id| id == check_id)
                    .unwrap_or(false),
                Err(_) => entry == check_id,
            }
        })
    }

    /// Whether `check_id` is declared, not outstanding, and bound to an
    /// `ADMITTED` skill-resolution outcome (TA §58.9). Only an admitted
    /// declared check supports a `VERIFIED` validation verdict.
    pub fn check_is_admitted(&self, check_id: &str) -> bool {
        self.declares_check(check_id)
            && !self.is_check_unresolved(check_id)
            && self
                .check_binding(check_id)
                .map(|binding| binding.outcome == "ADMITTED")
                .unwrap_or(false)
    }
}

/// One executed scenario step (schema §2.51).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScenarioStep {
    /// `stepIndex` field of the canonical record.
    pub step_index: u32,
    /// `kind` field of the canonical record.
    pub kind: ScenarioStepKind,
    /// `target` field of the canonical record.
    pub target: String,
    /// `input` field of the canonical record.
    pub input: String,
    /// `timeoutMs` field of the canonical record.
    pub timeout_ms: u64,
    /// `expected` field of the canonical record.
    pub expected: String,
    /// `result` field of the canonical record.
    pub result: ScenarioStepResult,
    /// `screenshotRef` field of the canonical record.
    pub screenshot_ref: Option<String>,
    /// `logcatRange` field of the canonical record.
    pub logcat_range: Option<String>,
}

/// One verification run (schema §2.53; TA §64.5).
///
/// `authoredAtRevision` and `assertionTiming` let the completion authority
/// weight assertion timing without re-deriving it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VerificationRun {
    /// `runId` field of the canonical record.
    pub run_id: String,
    /// `mutationId` field of the canonical record.
    pub mutation_id: String,
    /// `method` field of the canonical record.
    pub method: VerificationMethod,
    /// `surfaces` field of the canonical record.
    pub surfaces: Vec<String>,
    /// `outcome` field of the canonical record.
    pub outcome: VerificationOutcome,
    /// `evidenceRefs` field of the canonical record.
    pub evidence_refs: Vec<String>,
    /// `durationMs` field of the canonical record.
    pub duration_ms: u64,
    /// `ranAtRevision` field of the canonical record.
    pub ran_at_revision: String,
    /// `authoredAtRevision` field of the canonical record.
    pub authored_at_revision: String,
    /// `assertionTiming` field of the canonical record.
    pub assertion_timing: AssertionTiming,
}

impl VerificationRun {
    /// Only a passing run advances a mutation; vacuous and skipped runs do not.
    pub fn advances(&self) -> bool {
        self.outcome == VerificationOutcome::Passed
    }
}

/// One cross-profile divergence (schema §2.54; TA §65.4).
///
/// The record stays open until the scenario agrees on every profile; repair
/// re-runs the full matrix, not only the failing profile.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScenarioDivergence {
    /// `divergenceId` field of the canonical record.
    pub divergence_id: String,
    /// `scenarioId` field of the canonical record.
    pub scenario_id: String,
    /// `passingEmulatorProfiles` field of the canonical record.
    pub passing_emulator_profiles: Vec<String>,
    /// `failingEmulatorProfiles` field of the canonical record.
    pub failing_emulator_profiles: Vec<String>,
    /// `differingAttributes` field of the canonical record.
    pub differing_attributes: Vec<DivergenceAttribute>,
    /// `classification` field of the canonical record.
    pub classification: DivergenceClassification,
    /// `evidenceRefs` field of the canonical record.
    pub evidence_refs: Vec<String>,
}

impl ScenarioDivergence {
    /// Build spec §59.4 assigns a divergence the defect outcome regardless of
    /// the implementation-level `environment_limitation` annotation.
    pub fn is_defect_outcome(&self) -> bool {
        true
    }
}

token_enum! {
    /// `E2EScenario.determinismStatus` (schema §1.20; BS §56.2).
    pub enum DeterminismStatus {
        /// Reproducible under the recorded seed and basis.
        Deterministic => "DETERMINISTIC",
        /// Sometimes passes; quarantined from completion evidence.
        Flaky => "FLAKY",
        /// Not reproducible.
        Nondeterministic => "NONDETERMINISTIC",
    }
}

/// An end-to-end scenario derived for acceptance criteria (schema §1.20;
/// BS §56.2; ADR-225).
///
/// The scenario is the executable unit behind `CONTRACT.RUNTIME.E2E`. Steps are
/// carried as canonical references: the step record itself is `ScenarioStep`
/// (schema §2.51), and this record does not redefine it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct E2EScenario {
    /// `scenarioId` field of the canonical record.
    pub scenario_id: String,
    /// `requirementIds` field of the canonical record.
    pub requirement_ids: Vec<String>,
    /// `preconditions` field of the canonical record.
    pub preconditions: Vec<String>,
    /// `seedData` field of the canonical record.
    pub seed_data: String,
    /// `steps` field of the canonical record: ordered UI, system, and user-like
    /// interaction actions.
    pub steps: Vec<String>,
    /// `assertions` field of the canonical record.
    pub assertions: Vec<String>,
    /// `interactionMethod` field of the canonical record.
    pub interaction_method: String,
    /// `observedState` field of the canonical record.
    pub observed_state: String,
    /// `expectedPersistedState` field of the canonical record.
    pub expected_persisted_state: String,
    /// `teardown` field of the canonical record.
    pub teardown: String,
    /// `devices` field of the canonical record.
    pub devices: Vec<String>,
    /// `deterministic` field of the canonical record.
    pub deterministic: bool,
    /// `coverageDimensions` field of the canonical record.
    pub coverage_dimensions: Vec<String>,
    /// `applicableInvariants` field of the canonical record.
    pub applicable_invariants: Vec<String>,
    /// `metamorphicRelations` field of the canonical record.
    pub metamorphic_relations: Vec<String>,
    /// `faultInjectionPlan` field of the canonical record.
    pub fault_injection_plan: String,
    /// `baselineScenarioRunId` field of the canonical record.
    pub baseline_scenario_run_id: Option<String>,
    /// `failingScenarioRunId` field of the canonical record.
    pub failing_scenario_run_id: Option<String>,
    /// `repairedScenarioRunId` field of the canonical record.
    pub repaired_scenario_run_id: Option<String>,
    /// `regressionScenarioRunIds` field of the canonical record.
    pub regression_scenario_run_ids: Vec<String>,
    /// `determinismStatus` field of the canonical record.
    pub determinism_status: DeterminismStatus,
    /// `evidenceValidity` field of the canonical record.
    pub evidence_validity: String,
}

impl E2EScenario {
    /// Only a deterministic scenario may support completion evidence
    /// (BS §56.2; the TA §62.4 determinism rule).
    pub fn is_usable_as_evidence(&self) -> bool {
        self.deterministic && self.determinism_status == DeterminismStatus::Deterministic
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_tokens_are_exact() {
        assert_eq!(ScenarioStepKind::ProbeState.as_str(), "probe_state");
        assert_eq!(
            VerificationMethod::IncrementalCompile.as_str(),
            "incremental_compile"
        );
        assert_eq!(VerificationOutcome::Vacuous.as_str(), "vacuous");
        assert_eq!(AssertionTiming::PostHoc.as_str(), "post_hoc");
        assert_eq!(
            DivergenceAttribute::NetworkProfile.as_str(),
            "networkProfile"
        );
        assert_eq!(
            DivergenceClassification::EnvironmentLimitation.as_str(),
            "environment_limitation"
        );
    }

    #[test]
    fn only_a_passing_run_advances() {
        let mut run = VerificationRun {
            outcome: VerificationOutcome::Skipped,
            ..VerificationRun::default()
        };
        assert!(!run.advances());
        run.outcome = VerificationOutcome::Vacuous;
        assert!(!run.advances());
        run.outcome = VerificationOutcome::Passed;
        assert!(run.advances());
    }

    #[test]
    fn the_plan_keeps_its_documented_snake_case_field_names() {
        let plan = ValidationPlan {
            plan_id: "p".into(),
            task_id: "t".into(),
            project_revision: "r".into(),
            affected_nodes: vec![],
            required_checks: vec!["build".into()],
            focused_checks: vec![],
            expanded_checks: vec![],
            risk_score: 0.5,
            device_matrix: vec![],
            resource_reservations: vec![],
            stop_conditions: vec![],
            evidence_requirements: vec![],
            program: "gradlew".into(),
            args: vec!["assembleDebug".into()],
            expected_outcome: "success".into(),
            owner: "android.build".into(),
            check_bindings: vec![],
            unresolved_mandatory_checks: vec!["build".into()],
        };
        let json = serde_json::to_value(&plan).unwrap();
        assert_eq!(json["plan_id"], "p");
        assert_eq!(json["program"], "gradlew");
        assert_eq!(json["args"][0], "assembleDebug");
        assert_eq!(json["expected_outcome"], "success");
        assert_eq!(json["owner"], "android.build");
        assert_eq!(json["unresolved_mandatory_checks"][0], "build");
        assert!(plan.has_unresolved_mandatory_checks());
        assert_eq!(
            plan.mandatory_check_ids().collect::<Vec<_>>(),
            vec!["build"]
        );
    }

    #[test]
    fn only_a_deterministic_scenario_is_evidence() {
        let mut scenario = E2EScenario {
            deterministic: true,
            determinism_status: DeterminismStatus::Deterministic,
            ..E2EScenario::default()
        };
        assert!(scenario.is_usable_as_evidence());
        scenario.determinism_status = DeterminismStatus::Flaky;
        assert!(!scenario.is_usable_as_evidence());
    }

    #[test]
    fn divergence_is_always_a_defect_outcome() {
        let divergence = ScenarioDivergence {
            classification: DivergenceClassification::EnvironmentLimitation,
            ..ScenarioDivergence::default()
        };
        assert!(divergence.is_defect_outcome());
    }
}
