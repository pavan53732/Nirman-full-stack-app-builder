//! The `WorkerCompatibilityValidator` four-dimensional pre-dispatch audit
//! (M125; TA §71.8; BS §23.4).
//!
//! The validator is part of `DelegationManager`, which is supervisor-hosted:
//! only the supervisor issues a `DelegationGrant` or dispatches a worker. This
//! module is the pure audit those decisions read. It compares a task's declared
//! needs against a candidate model and sandbox profile and reports typed
//! findings; it never grants, dispatches, or records a decision.
//!
//! The four dimensions are exactly the ones TA §71.8 defines:
//!
//! 1. *Context Capacity Match*: the assembled context package must not exceed
//!    the model profile's verified attendable context capacity.
//! 2. *Modal Capability Match*: a task that needs visual verification needs a
//!    model that declares multimodal vision support.
//! 3. *Structured Output Match*: a task that needs schema-validated proposals
//!    needs a model with native or grammar-constrained structured output.
//! 4. *Toolchain Profile & AppContainer Ceiling*: the sandbox profile must
//!    encompass every file, path, and `ToolBroker` capability the task needs.
//!
//! A failed audit does not dispatch an invalid worker: the supervisor escalates
//! the model profile or routes to an alternate qualified worker role and
//! records `INCOMPATIBLE_WORKER_PROFILE` (TA §71.8).

use std::fmt;

/// The four audit dimensions of TA §71.8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CompatibilityAuditDimension {
    /// Context capacity match.
    ContextCapacityMatch,
    /// Modal capability match.
    ModalCapabilityMatch,
    /// Structured output match.
    StructuredOutputMatch,
    /// Toolchain profile and AppContainer ceiling.
    ToolchainProfileAndAppContainerCeiling,
}

impl CompatibilityAuditDimension {
    /// Every dimension, in the order TA §71.8 lists them.
    pub const ALL: [Self; 4] = [
        Self::ContextCapacityMatch,
        Self::ModalCapabilityMatch,
        Self::StructuredOutputMatch,
        Self::ToolchainProfileAndAppContainerCeiling,
    ];

    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ContextCapacityMatch => "context_capacity_match",
            Self::ModalCapabilityMatch => "modal_capability_match",
            Self::StructuredOutputMatch => "structured_output_match",
            Self::ToolchainProfileAndAppContainerCeiling => {
                "toolchain_profile_and_app_container_ceiling"
            }
        }
    }
}

/// The declared needs of one task and the candidate's declared capabilities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerCompatibilityRequirements {
    /// The assembled context package size, in the unit both capacities use.
    pub task_package_size: u64,
    /// The candidate model profile's verified attendable context capacity.
    pub model_context_capacity: u64,
    /// Whether the task needs visual verification.
    pub requires_vision: bool,
    /// Whether the candidate model declares multimodal vision support.
    pub model_declares_vision: bool,
    /// Whether the task contract requires schema-validated proposals.
    pub requires_structured_output: bool,
    /// Whether the candidate model supports native or grammar-constrained
    /// structured output.
    pub model_supports_structured_output: bool,
    /// Paths the task must reach.
    pub required_paths: Vec<String>,
    /// Paths the AppContainer sandbox profile encompasses.
    pub sandbox_paths: Vec<String>,
    /// `ToolBroker` capabilities the task needs.
    pub required_capabilities: Vec<String>,
    /// Capabilities the sandbox profile encompasses.
    pub sandbox_capabilities: Vec<String>,
}

/// Why the audit input is malformed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompatibilityDefect {
    /// A required path is blank.
    BlankRequiredPath {
        /// The position of the offending path.
        index: usize,
    },
    /// A required capability is blank.
    BlankRequiredCapability {
        /// The position of the offending capability.
        index: usize,
    },
}

impl fmt::Display for CompatibilityDefect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BlankRequiredPath { index } => {
                write!(formatter, "required path {index} is blank")
            }
            Self::BlankRequiredCapability { index } => {
                write!(formatter, "required capability {index} is blank")
            }
        }
    }
}

impl std::error::Error for CompatibilityDefect {}

impl WorkerCompatibilityRequirements {
    /// Validate the lists the audit will compare.
    pub fn validate(&self) -> Result<(), CompatibilityDefect> {
        for (index, path) in self.required_paths.iter().enumerate() {
            if path.trim().is_empty() {
                return Err(CompatibilityDefect::BlankRequiredPath { index });
            }
        }
        for (index, capability) in self.required_capabilities.iter().enumerate() {
            if capability.trim().is_empty() {
                return Err(CompatibilityDefect::BlankRequiredCapability { index });
            }
        }
        Ok(())
    }
}

/// One failed check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompatibilityFinding {
    /// The context package is larger than the model can attend to.
    ContextCapacityExceeded {
        /// The package size.
        task_package_size: u64,
        /// The model capacity.
        model_context_capacity: u64,
    },
    /// The task needs vision and the model declares none.
    VisionRequiredButUnsupported,
    /// The task needs structured output and the model does not support it.
    StructuredOutputRequiredButUnsupported,
    /// A required path is outside the sandbox ceiling.
    PathOutsideSandboxCeiling {
        /// The offending path.
        path: String,
    },
    /// A required capability is outside the sandbox ceiling.
    CapabilityOutsideSandboxCeiling {
        /// The offending capability.
        capability: String,
    },
}

impl CompatibilityFinding {
    /// The dimension this finding belongs to.
    pub fn dimension(&self) -> CompatibilityAuditDimension {
        match self {
            Self::ContextCapacityExceeded { .. } => {
                CompatibilityAuditDimension::ContextCapacityMatch
            }
            Self::VisionRequiredButUnsupported => CompatibilityAuditDimension::ModalCapabilityMatch,
            Self::StructuredOutputRequiredButUnsupported => {
                CompatibilityAuditDimension::StructuredOutputMatch
            }
            Self::PathOutsideSandboxCeiling { .. }
            | Self::CapabilityOutsideSandboxCeiling { .. } => {
                CompatibilityAuditDimension::ToolchainProfileAndAppContainerCeiling
            }
        }
    }

    /// The documented token.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ContextCapacityExceeded { .. } => "context_capacity_exceeded",
            Self::VisionRequiredButUnsupported => "vision_required_but_unsupported",
            Self::StructuredOutputRequiredButUnsupported => {
                "structured_output_required_but_unsupported"
            }
            Self::PathOutsideSandboxCeiling { .. } => "path_outside_sandbox_ceiling",
            Self::CapabilityOutsideSandboxCeiling { .. } => "capability_outside_sandbox_ceiling",
        }
    }
}

/// What the supervisor can do about an incompatibility (TA §71.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompatibilityRemediation {
    /// Escalate the model profile.
    EscalateModelProfile,
    /// Route to an alternate qualified worker role.
    RouteAlternateWorkerRole,
}

impl CompatibilityRemediation {
    /// The documented token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EscalateModelProfile => "escalate_model_profile",
            Self::RouteAlternateWorkerRole => "route_alternate_worker_role",
        }
    }
}

/// The result of the four-dimensional audit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerCompatibilityAudit {
    /// Every failed check, in dimension order.
    pub findings: Vec<CompatibilityFinding>,
}

impl WorkerCompatibilityAudit {
    /// Run the audit.
    pub fn run(
        requirements: &WorkerCompatibilityRequirements,
    ) -> Result<Self, CompatibilityDefect> {
        requirements.validate()?;
        let mut findings = Vec::new();

        if requirements.task_package_size > requirements.model_context_capacity {
            findings.push(CompatibilityFinding::ContextCapacityExceeded {
                task_package_size: requirements.task_package_size,
                model_context_capacity: requirements.model_context_capacity,
            });
        }
        if requirements.requires_vision && !requirements.model_declares_vision {
            findings.push(CompatibilityFinding::VisionRequiredButUnsupported);
        }
        if requirements.requires_structured_output && !requirements.model_supports_structured_output
        {
            findings.push(CompatibilityFinding::StructuredOutputRequiredButUnsupported);
        }
        for path in &requirements.required_paths {
            if !requirements
                .sandbox_paths
                .iter()
                .any(|allowed| path_encompassed(path, allowed))
            {
                findings
                    .push(CompatibilityFinding::PathOutsideSandboxCeiling { path: path.clone() });
            }
        }
        for capability in &requirements.required_capabilities {
            if !requirements
                .sandbox_capabilities
                .iter()
                .any(|allowed| allowed == capability)
            {
                findings.push(CompatibilityFinding::CapabilityOutsideSandboxCeiling {
                    capability: capability.clone(),
                });
            }
        }

        Ok(Self { findings })
    }

    /// Whether every dimension passed.
    pub fn is_compatible(&self) -> bool {
        self.findings.is_empty()
    }

    /// The token the supervisor records when the audit fails.
    pub fn rejection_token(&self) -> Option<&'static str> {
        if self.is_compatible() {
            None
        } else {
            Some("INCOMPATIBLE_WORKER_PROFILE")
        }
    }

    /// The dimensions that failed, in dimension order.
    pub fn failed_dimensions(&self) -> Vec<CompatibilityAuditDimension> {
        CompatibilityAuditDimension::ALL
            .iter()
            .copied()
            .filter(|dimension| {
                self.findings
                    .iter()
                    .any(|finding| finding.dimension() == *dimension)
            })
            .collect()
    }

    /// The remediations the findings support, deduplicated and ordered.
    pub fn remediation(&self) -> Vec<CompatibilityRemediation> {
        let mut remediations = Vec::new();
        if self.findings.iter().any(|finding| {
            !matches!(
                finding.dimension(),
                CompatibilityAuditDimension::ToolchainProfileAndAppContainerCeiling
            )
        }) {
            remediations.push(CompatibilityRemediation::EscalateModelProfile);
        }
        if self.findings.iter().any(|finding| {
            finding.dimension()
                == CompatibilityAuditDimension::ToolchainProfileAndAppContainerCeiling
        }) {
            remediations.push(CompatibilityRemediation::RouteAlternateWorkerRole);
        }
        remediations
    }
}

/// Whether an allowed sandbox path encompasses a required path.
///
/// Separators are normalized, and a directory encompasses its descendants. An
/// unproven match counts as outside the ceiling, so the audit fails closed.
fn path_encompassed(required: &str, allowed: &str) -> bool {
    let required = required.replace('\\', "/");
    let allowed = allowed.replace('\\', "/");
    let required = required.trim_end_matches('/');
    let allowed = allowed.trim_end_matches('/');
    required == allowed || (!allowed.is_empty() && required.starts_with(&format!("{allowed}/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn requirements() -> WorkerCompatibilityRequirements {
        WorkerCompatibilityRequirements {
            task_package_size: 1_000,
            model_context_capacity: 2_000,
            requires_vision: false,
            model_declares_vision: false,
            requires_structured_output: false,
            model_supports_structured_output: false,
            required_paths: vec!["C:\\project\\src\\main.kt".to_owned()],
            sandbox_paths: vec!["C:\\project".to_owned()],
            required_capabilities: vec!["edit_file".to_owned()],
            sandbox_capabilities: vec!["edit_file".to_owned()],
        }
    }

    #[test]
    fn a_fully_supported_task_is_compatible() {
        let audit = WorkerCompatibilityAudit::run(&requirements()).unwrap();
        assert!(audit.is_compatible());
        assert_eq!(audit.rejection_token(), None);
        assert!(audit.failed_dimensions().is_empty());
        assert!(audit.remediation().is_empty());
    }

    #[test]
    fn the_four_dimensions_are_represented() {
        assert_eq!(CompatibilityAuditDimension::ALL.len(), 4);
        let tokens: Vec<&str> = CompatibilityAuditDimension::ALL
            .iter()
            .map(|dimension| dimension.as_str())
            .collect();
        assert_eq!(
            tokens,
            [
                "context_capacity_match",
                "modal_capability_match",
                "structured_output_match",
                "toolchain_profile_and_app_container_ceiling"
            ]
        );
    }

    #[test]
    fn context_capacity_is_an_upper_bound_inclusive() {
        let mut value = requirements();
        value.task_package_size = value.model_context_capacity;
        assert!(
            WorkerCompatibilityAudit::run(&value)
                .unwrap()
                .is_compatible()
        );

        value.task_package_size = value.model_context_capacity + 1;
        let audit = WorkerCompatibilityAudit::run(&value).unwrap();
        assert_eq!(
            audit.findings,
            vec![CompatibilityFinding::ContextCapacityExceeded {
                task_package_size: 2_001,
                model_context_capacity: 2_000
            }]
        );
        assert_eq!(audit.rejection_token(), Some("INCOMPATIBLE_WORKER_PROFILE"));
        assert_eq!(
            audit.remediation(),
            vec![CompatibilityRemediation::EscalateModelProfile]
        );
    }

    #[test]
    fn vision_and_structured_output_are_checked_only_when_required() {
        let mut value = requirements();
        value.requires_vision = true;
        let audit = WorkerCompatibilityAudit::run(&value).unwrap();
        assert_eq!(
            audit.findings,
            vec![CompatibilityFinding::VisionRequiredButUnsupported]
        );

        value.model_declares_vision = true;
        value.requires_structured_output = true;
        let audit = WorkerCompatibilityAudit::run(&value).unwrap();
        assert_eq!(
            audit.findings,
            vec![CompatibilityFinding::StructuredOutputRequiredButUnsupported]
        );

        value.model_supports_structured_output = true;
        assert!(
            WorkerCompatibilityAudit::run(&value)
                .unwrap()
                .is_compatible()
        );
    }

    #[test]
    fn a_path_is_encompassed_by_a_parent_directory() {
        assert!(path_encompassed("C:\\project\\src\\main.kt", "C:\\project"));
        assert!(path_encompassed("C:/project/src/main.kt", "C:\\project"));
        assert!(path_encompassed("C:\\project", "C:\\project"));
        assert!(!path_encompassed("C:\\other\\main.kt", "C:\\project"));
        // A shared prefix is not a parent directory.
        assert!(!path_encompassed(
            "C:\\project-other\\main.kt",
            "C:\\project"
        ));
    }

    #[test]
    fn sandbox_paths_and_capabilities_are_a_ceiling() {
        let mut value = requirements();
        value.required_paths = vec!["C:\\elsewhere\\main.kt".to_owned()];
        value.required_capabilities = vec!["run_process".to_owned()];
        let audit = WorkerCompatibilityAudit::run(&value).unwrap();
        assert_eq!(
            audit.findings,
            vec![
                CompatibilityFinding::PathOutsideSandboxCeiling {
                    path: "C:\\elsewhere\\main.kt".to_owned()
                },
                CompatibilityFinding::CapabilityOutsideSandboxCeiling {
                    capability: "run_process".to_owned()
                }
            ]
        );
        assert_eq!(
            audit.failed_dimensions(),
            vec![CompatibilityAuditDimension::ToolchainProfileAndAppContainerCeiling]
        );
        assert_eq!(
            audit.remediation(),
            vec![CompatibilityRemediation::RouteAlternateWorkerRole]
        );
    }

    #[test]
    fn mixed_findings_offer_both_remediations() {
        let mut value = requirements();
        value.task_package_size = 3_000;
        value.required_capabilities = vec!["run_process".to_owned()];
        let audit = WorkerCompatibilityAudit::run(&value).unwrap();
        assert_eq!(
            audit.remediation(),
            vec![
                CompatibilityRemediation::EscalateModelProfile,
                CompatibilityRemediation::RouteAlternateWorkerRole
            ]
        );
    }

    #[test]
    fn blank_requirements_are_rejected() {
        let mut value = requirements();
        value.required_paths = vec!["  ".to_owned()];
        assert_eq!(
            WorkerCompatibilityAudit::run(&value),
            Err(CompatibilityDefect::BlankRequiredPath { index: 0 })
        );
    }
}
