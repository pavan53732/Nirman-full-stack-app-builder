//! The `CYCLE_INPUT` the supervisor delivers to a worker (TA §3.5, §71.1).
//!
//! A cycle input is the re-grounded working set of one reasoning pass: the
//! goal, the task context, prior observations, open hypotheses, rejected
//! strategies, pending evidence triggers, and the effort grant. Every item is
//! held **by reference**; this crate never sees assembled context content.

use nirman_worker_ipc::SupervisorMessage;

use crate::engine::ReasoningError;
use crate::wire;

/// The effort level a `ReasoningSettings` grant carries (TA §24.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffortLevel {
    /// The default effort.
    Normal,
    /// More effort than normal.
    Extended,
    /// Deep deliberation.
    Deep,
    /// The maximum effort the provider admits.
    Exhaustive,
}

impl EffortLevel {
    /// The canonical wire token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Extended => "EXTENDED",
            Self::Deep => "DEEP",
            Self::Exhaustive => "EXHAUSTIVE",
        }
    }

    /// Parse a canonical token, case-insensitively.
    pub fn from_token(token: &str) -> Option<Self> {
        match token.to_ascii_uppercase().as_str() {
            "NORMAL" => Some(Self::Normal),
            "EXTENDED" => Some(Self::Extended),
            "DEEP" => Some(Self::Deep),
            "EXHAUSTIVE" => Some(Self::Exhaustive),
            _ => None,
        }
    }
}

/// A reference to one context item. It carries an identity, never content.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ContextItemRef {
    /// A project file, by path.
    File {
        /// The workspace-relative path.
        path: String,
    },
    /// A symbol, by symbol identity.
    Symbol {
        /// The symbol identity.
        symbol_id: String,
    },
    /// An observation or evidence record, by identity.
    Observation {
        /// The observation identity.
        observation_id: String,
    },
    /// A memory entry, by identity.
    MemoryEntry {
        /// The memory entry identity.
        memory_id: String,
    },
}

impl ContextItemRef {
    /// The reference kind token.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::File { .. } => "file",
            Self::Symbol { .. } => "symbol",
            Self::Observation { .. } => "observation",
            Self::MemoryEntry { .. } => "memory",
        }
    }

    /// The identity this reference names.
    pub fn reference(&self) -> &str {
        match self {
            Self::File { path } => path,
            Self::Symbol { symbol_id } => symbol_id,
            Self::Observation { observation_id } => observation_id,
            Self::MemoryEntry { memory_id } => memory_id,
        }
    }
}

/// A prior observation summary, by reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservationRef {
    /// The observation identity.
    pub observation_id: String,
    /// A short summary of what was observed.
    pub summary: String,
}

/// An open hypothesis, by reference (TA §71.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HypothesisRef {
    /// The hypothesis identity.
    pub hypothesis_id: String,
    /// The hypothesis statement.
    pub statement: String,
}

/// A strategy already rejected, with the reason it was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedStrategy {
    /// The rejected strategy.
    pub strategy: String,
    /// Why it was rejected.
    pub rejection_reason: String,
    /// The failure signature it matched, when it matched one.
    pub failure_signature_id: Option<String>,
}

/// A pending evidence-acquisition trigger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceTriggerRef {
    /// The trigger identity.
    pub trigger_id: String,
}

/// A granted effort level, by grant identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffortGrantRef {
    /// The grant identity.
    pub grant_id: String,
    /// The effort level the supervisor admitted.
    pub effort_level: EffortLevel,
}

/// The re-grounded input of one reasoning cycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleInput {
    /// The cycle identity.
    pub cycle_id: String,
    /// The task identity.
    pub task_id: String,
    /// The objective of the cycle.
    pub goal: String,
    /// Context items the cycle may reference.
    pub task_context: Vec<ContextItemRef>,
    /// Observations already made.
    pub prior_observations: Vec<ObservationRef>,
    /// Open hypotheses.
    pub hypotheses: Vec<HypothesisRef>,
    /// Strategies already rejected.
    pub rejected_strategies: Vec<RejectedStrategy>,
    /// Evidence-acquisition triggers still pending.
    pub pending_evidence_triggers: Vec<EvidenceTriggerRef>,
    /// The effort grant, when one was issued.
    pub effort_grant: Option<EffortGrantRef>,
    /// Active constraints that must not be evicted.
    pub active_constraints: Vec<String>,
    /// Decisions locked for the cycle.
    pub locked_decisions: Vec<String>,
    /// Capabilities the cycle intends to need.
    pub required_capabilities: Vec<String>,
    /// The worker identity.
    pub worker_id: String,
    /// The provider identity the response came from.
    pub provider_id: String,
    /// The input revision the cycle is grounded on.
    pub input_revision: String,
}

impl CycleInput {
    /// Parse a `CYCLE_INPUT` payload.
    ///
    /// `cycleId`, `taskId`, and `goal` are required; the remaining fields
    /// default to empty when the supervisor omits them.
    pub fn from_supervisor_message(message: &SupervisorMessage) -> Result<Self, ReasoningError> {
        let cycle_id = wire::field_str(message, "cycleId").ok_or_else(|| {
            ReasoningError::MalformedCycleInput {
                field: "cycleId".to_owned(),
            }
        })?;
        let task_id = wire::field_str(message, "taskId").ok_or_else(|| {
            ReasoningError::MalformedCycleInput {
                field: "taskId".to_owned(),
            }
        })?;
        let goal = wire::field_str(message, "goal").ok_or_else(|| {
            ReasoningError::MalformedCycleInput {
                field: "goal".to_owned(),
            }
        })?;

        let task_context = message
            .payload
            .get("taskContext")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let kind = item.get("kind")?.as_str()?;
                        let reference = item.get("reference")?.as_str()?.to_owned();
                        match kind {
                            "file" => Some(ContextItemRef::File { path: reference }),
                            "symbol" => Some(ContextItemRef::Symbol {
                                symbol_id: reference,
                            }),
                            "observation" => Some(ContextItemRef::Observation {
                                observation_id: reference,
                            }),
                            "memory" => Some(ContextItemRef::MemoryEntry {
                                memory_id: reference,
                            }),
                            _ => None,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        let prior_observations = message
            .payload
            .get("priorObservations")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        Some(ObservationRef {
                            observation_id: item.get("observationId")?.as_str()?.to_owned(),
                            summary: item.get("summary")?.as_str()?.to_owned(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let hypotheses = message
            .payload
            .get("hypotheses")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        Some(HypothesisRef {
                            hypothesis_id: item.get("hypothesisId")?.as_str()?.to_owned(),
                            statement: item.get("statement")?.as_str()?.to_owned(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let rejected_strategies = message
            .payload
            .get("rejectedStrategies")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        Some(RejectedStrategy {
                            strategy: item.get("strategy")?.as_str()?.to_owned(),
                            rejection_reason: item.get("rejectionReason")?.as_str()?.to_owned(),
                            failure_signature_id: item
                                .get("failureSignatureId")
                                .and_then(|value| value.as_str())
                                .map(str::to_owned),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let pending_evidence_triggers = wire::field_strings(message, "pendingEvidenceTriggers")
            .into_iter()
            .map(|trigger_id| EvidenceTriggerRef { trigger_id })
            .collect();

        let effort_grant = message.payload.get("effortGrant").and_then(|value| {
            let grant_id = value.get("grantId")?.as_str()?.to_owned();
            let effort_level = EffortLevel::from_token(value.get("effortLevel")?.as_str()?)?;
            Some(EffortGrantRef {
                grant_id,
                effort_level,
            })
        });

        Ok(Self {
            cycle_id: cycle_id.to_owned(),
            task_id: task_id.to_owned(),
            goal: goal.to_owned(),
            task_context,
            prior_observations,
            hypotheses,
            rejected_strategies,
            pending_evidence_triggers,
            effort_grant,
            active_constraints: wire::field_strings(message, "activeConstraints"),
            locked_decisions: wire::field_strings(message, "lockedDecisions"),
            required_capabilities: wire::field_strings(message, "requiredCapabilities"),
            worker_id: wire::field_str_or_empty(message, "workerId"),
            provider_id: wire::field_str_or_empty(message, "providerId"),
            input_revision: wire::field_str_or_empty(message, "inputRevision"),
        })
    }
}
