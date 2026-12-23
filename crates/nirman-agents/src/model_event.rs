//! Normalized `MODEL_EVENT` parsing into approved structured artifacts
//! (TA §24.4, §55.1, §71.1).
//!
//! The worker receives normalized events, never the assembled package or the
//! provider request. This module keeps only **approved structured artifacts**:
//! `text_delta` and `reasoning_delta` content is dropped at the parse boundary
//! and no type here has a field that could hold raw model text. Private
//! chain-of-thought is therefore neither persisted nor transmitted.

use nirman_worker_ipc::SupervisorMessage;

use crate::engine::ReasoningError;
use crate::wire;

/// The canonical `ModelEvent.type` tokens (schemas §2.22).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelEventType {
    /// The request started.
    Started,
    /// A text delta.
    TextDelta,
    /// A reasoning delta; its content is never retained.
    ReasoningDelta,
    /// A tool-call delta.
    ToolCallDelta,
    /// A complete tool call.
    ToolCallComplete,
    /// Usage telemetry.
    Usage,
    /// The response completed.
    Completed,
    /// The response failed.
    Failed,
    /// The response was cancelled.
    Cancelled,
}

impl ModelEventType {
    /// The canonical wire token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::TextDelta => "text_delta",
            Self::ReasoningDelta => "reasoning_delta",
            Self::ToolCallDelta => "tool_call_delta",
            Self::ToolCallComplete => "tool_call_complete",
            Self::Usage => "usage",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    /// Parse a canonical token.
    pub fn from_token(token: &str) -> Option<Self> {
        match token {
            "started" => Some(Self::Started),
            "text_delta" => Some(Self::TextDelta),
            "reasoning_delta" => Some(Self::ReasoningDelta),
            "tool_call_delta" => Some(Self::ToolCallDelta),
            "tool_call_complete" => Some(Self::ToolCallComplete),
            "usage" => Some(Self::Usage),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    /// Whether this event ends the stream.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

/// Whether a proposed action changes the workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    /// A read-only observation.
    Observation,
    /// A workspace mutation.
    Mutation,
}

impl ActionKind {
    /// The wire token used by the normalized action artifact.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observation => "observation",
            Self::Mutation => "mutation",
        }
    }

    /// Parse the wire token.
    pub fn from_token(token: &str) -> Option<Self> {
        match token {
            "observation" => Some(Self::Observation),
            "mutation" => Some(Self::Mutation),
            _ => None,
        }
    }

    /// Whether this action mutates the workspace.
    pub fn is_mutation(self) -> bool {
        matches!(self, Self::Mutation)
    }
}

/// One named action argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionArgument {
    /// The argument name.
    pub name: String,
    /// The argument value.
    pub value: String,
}

/// An approved structured artifact extracted from a model event.
#[derive(Debug, Clone, PartialEq)]
pub enum StructuredArtifact {
    /// A candidate strategy with its rationale summary and the evidence it
    /// rests on.
    Strategy {
        /// The strategy.
        strategy: String,
        /// Why it is a candidate.
        rationale: String,
        /// The evidence identities this strategy cites (`evidenceIds`). They
        /// are the strategy's own selection basis: a sibling artifact's
        /// evidence is not this strategy's justification.
        evidence_ids: Vec<String>,
    },
    /// A hypothesis.
    Hypothesis {
        /// The hypothesis identity.
        hypothesis_id: String,
        /// The hypothesis statement.
        statement: String,
    },
    /// An evidence reference.
    Evidence {
        /// The evidence identity.
        evidence_id: String,
        /// What the evidence shows.
        summary: String,
    },
    /// A stated uncertainty.
    Uncertainty {
        /// The uncertainty.
        statement: String,
    },
    /// A confidence value in `0.0..=1.0`.
    Confidence {
        /// The confidence.
        value: f64,
    },
    /// The expected effect of the selected strategy.
    ExpectedEffect {
        /// The expected effect.
        statement: String,
    },
    /// A proposed action.
    Action {
        /// Whether the action mutates the workspace.
        kind: ActionKind,
        /// The capability the action invokes.
        capability_id: String,
        /// The action arguments.
        arguments: Vec<ActionArgument>,
        /// The frontier item the action targets, for a mutation.
        target_frontier_item_id: Option<String>,
        /// The evidence motivating the action, for a mutation.
        motivating_evidence_id: Option<String>,
        /// The risk class the model assigned, when it assigned one.
        risk_class: Option<String>,
    },
    /// A capability the action requires.
    RequiredCapability {
        /// The capability identity.
        capability_id: String,
    },
    /// One validation step.
    ValidationPlan {
        /// The validation method.
        method: String,
        /// The surface it validates.
        target_surface: String,
    },
    /// An assumption the strategy rests on.
    Assumption {
        /// The assumption.
        statement: String,
    },
}

/// One normalized model event. It can hold an approved structured artifact,
/// never raw model text.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelEvent {
    /// The logical request identity.
    pub request_id: String,
    /// The stream sequence number.
    pub sequence: u64,
    /// The event type.
    pub event_type: ModelEventType,
    /// The approved structured artifact, when the event carried one.
    pub artifact: Option<StructuredArtifact>,
    /// The provider finish reason, when supplied.
    pub finish_reason: Option<String>,
    /// The error text of a `failed` event.
    pub error: Option<String>,
}

impl ModelEvent {
    /// Parse a `MODEL_EVENT` payload.
    ///
    /// `text_delta` and `reasoning_delta` content is discarded here and never
    /// reaches a field of the returned value.
    pub fn from_supervisor_message(message: &SupervisorMessage) -> Result<Self, ReasoningError> {
        let request_id = wire::field_str_or_empty(message, "requestId");
        let sequence = wire::field_u64(message, "sequence").unwrap_or(0);
        let type_token = wire::field_str(message, "type").ok_or_else(|| {
            ReasoningError::MalformedModelEvent {
                field: "type".to_owned(),
            }
        })?;
        let event_type = ModelEventType::from_token(type_token).ok_or_else(|| {
            ReasoningError::UnknownEventType {
                token: type_token.to_owned(),
            }
        })?;

        let artifact = if matches!(
            event_type,
            ModelEventType::TextDelta | ModelEventType::ReasoningDelta
        ) {
            // Raw text and private reasoning are dropped at the boundary.
            None
        } else if let Some(content) = message.payload.get("content") {
            let required = |field: &str| -> Result<String, ReasoningError> {
                content
                    .get(field)
                    .and_then(|value| value.as_str())
                    .map(str::to_owned)
                    .ok_or_else(|| ReasoningError::MalformedModelEvent {
                        field: format!("content.{field}"),
                    })
            };
            let optional = |field: &str| -> Option<String> {
                content
                    .get(field)
                    .and_then(|value| value.as_str())
                    .map(str::to_owned)
            };
            match content.get("kind").and_then(|value| value.as_str()) {
                None => None,
                Some("strategy") => Some(StructuredArtifact::Strategy {
                    strategy: required("strategy")?,
                    rationale: optional("rationale").unwrap_or_default(),
                    evidence_ids: content
                        .get("evidenceIds")
                        .and_then(|value| value.as_array())
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|item| item.as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default(),
                }),
                Some("hypothesis") => Some(StructuredArtifact::Hypothesis {
                    hypothesis_id: required("hypothesisId")?,
                    statement: required("statement")?,
                }),
                Some("evidence") => Some(StructuredArtifact::Evidence {
                    evidence_id: required("evidenceId")?,
                    summary: optional("summary").unwrap_or_default(),
                }),
                Some("uncertainty") => Some(StructuredArtifact::Uncertainty {
                    statement: required("statement")?,
                }),
                Some("confidence") => Some(StructuredArtifact::Confidence {
                    value: content
                        .get("value")
                        .and_then(|value| value.as_f64())
                        .ok_or_else(|| ReasoningError::MalformedModelEvent {
                            field: "content.value".to_owned(),
                        })?,
                }),
                Some("expected_effect") => Some(StructuredArtifact::ExpectedEffect {
                    statement: required("statement")?,
                }),
                Some("action") => {
                    let kind_token = required("actionKind")?;
                    let kind = ActionKind::from_token(&kind_token).ok_or_else(|| {
                        ReasoningError::MalformedModelEvent {
                            field: "content.actionKind".to_owned(),
                        }
                    })?;
                    let arguments = content
                        .get("arguments")
                        .and_then(|value| value.as_array())
                        .map(|items| {
                            items
                                .iter()
                                .filter_map(|item| {
                                    Some(ActionArgument {
                                        name: item.get("name")?.as_str()?.to_owned(),
                                        value: item.get("value")?.as_str()?.to_owned(),
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(StructuredArtifact::Action {
                        kind,
                        capability_id: required("capabilityId")?,
                        arguments,
                        target_frontier_item_id: optional("targetFrontierItemId"),
                        motivating_evidence_id: optional("motivatingEvidenceId"),
                        risk_class: optional("riskClass"),
                    })
                }
                Some("required_capability") => Some(StructuredArtifact::RequiredCapability {
                    capability_id: required("capabilityId")?,
                }),
                Some("validation_plan") => Some(StructuredArtifact::ValidationPlan {
                    method: required("method")?,
                    target_surface: required("targetSurface")?,
                }),
                Some("assumption") => Some(StructuredArtifact::Assumption {
                    statement: required("statement")?,
                }),
                Some(other) => {
                    return Err(ReasoningError::UnknownArtifactKind {
                        kind: other.to_owned(),
                    });
                }
            }
        } else {
            None
        };

        Ok(Self {
            request_id,
            sequence,
            event_type,
            artifact,
            finish_reason: wire::field_str(message, "finishReason").map(str::to_owned),
            error: wire::field_str(message, "error").map(str::to_owned),
        })
    }
}

/// What observing one event produced.
#[derive(Debug, Clone, PartialEq)]
pub enum ModelEventOutcome {
    /// A structured artifact was recorded.
    Artifact(StructuredArtifact),
    /// The event carried nothing durable (a delta, usage, or start event).
    Discarded {
        /// The event type that was discarded.
        event_type: ModelEventType,
    },
    /// The stream reached `completed`.
    Terminal,
}
