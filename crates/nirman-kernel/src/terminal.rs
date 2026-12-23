//! Kernel-side terminal decisions (M32; TA §11.4, §57.7; BS §23.7, §80.3).
//!
//! The persistent terminal subsystem itself is owned by `TerminalSupervisor`
//! in `nirman-control-plane` (TA §57.7, §57.12): it owns ConPTY sessions, the
//! process group, the working directory and environment snapshot, rolling log
//! files, rotation, compression, and the durable `TerminalSession` records of
//! SCHEMAS §2.9. This module holds only the deterministic decisions the kernel
//! makes about a terminal's traffic:
//!
//! - [`InteractivePromptClass`] and [`PromptClassifier`]: the closed,
//!   non-extensible prompt-classifier set of BS §80.3 and §23.7.
//! - [`TerminalPromptPolicy`]: answers only declared safe prompts, and
//!   otherwise terminates safely, captures the prompt, and classifies the task
//!   as requiring a decision (TA §11.4).
//! - [`classify_process_activity`]: keeps registered dev servers and emulators
//!   from being mistaken for hung commands (TA §11.4).
//!
//! No decision here grants permission, owns a process, or writes a log.

use std::error::Error;
use std::fmt;

/// One class of the closed interactive-prompt set (BS §80.3; BS §23.7).
///
/// The set is closed and not user-configurable: expanding it would let a skill
/// reclassify a blocked prompt as safe and bypass the §23.7 gate. There is no
/// API to add a class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InteractivePromptClass {
    /// A known password or credential pattern.
    Credential,
    /// A confirmation pattern such as `[y/n]`, `yes/no`, or `continue?`.
    Confirmation,
    /// A TTY-readiness wait.
    TtyReadiness,
    /// A stdin-blocking read.
    StdinBlocking,
}

impl InteractivePromptClass {
    /// Every class of the closed set.
    pub const ALL: [Self; 4] = [
        Self::Credential,
        Self::Confirmation,
        Self::TtyReadiness,
        Self::StdinBlocking,
    ];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Credential => "CREDENTIAL",
            Self::Confirmation => "CONFIRMATION",
            Self::TtyReadiness => "TTY_READINESS",
            Self::StdinBlocking => "STDIN_BLOCKING",
        }
    }

    /// Whether no task policy may ever auto-answer this class.
    ///
    /// A credential prompt is never safe: the runtime does not type secrets
    /// into a terminal on the user's behalf.
    pub fn is_never_auto_answerable(self) -> bool {
        matches!(self, Self::Credential)
    }
}

impl fmt::Display for InteractivePromptClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What the terminal surface observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptObservation {
    /// The tail of the terminal output.
    pub output_tail: String,
    /// Whether stdin is ready to accept a write.
    pub stdin_ready: bool,
    /// Whether the process is blocked waiting on input.
    pub process_waiting_on_input: bool,
}

impl PromptObservation {
    /// An observation of a terminal tail with stdin ready and no blocking
    /// read.
    pub fn new(output_tail: impl Into<String>) -> Self {
        Self {
            output_tail: output_tail.into(),
            stdin_ready: true,
            process_waiting_on_input: false,
        }
    }
}

/// One classified interactive prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractivePromptClassification {
    /// The class.
    pub class: InteractivePromptClass,
    /// The literal signature that matched.
    pub matched_signature: String,
    /// The captured prompt text.
    pub captured_prompt: String,
}

/// The closed prompt classifier (BS §80.3; TA §11.4).
///
/// Classification is a deterministic, ordered first match over the fixed
/// signature set: credential, confirmation, TTY readiness, stdin blocking.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PromptClassifier;

/// Confirmation signatures.
const CONFIRMATION_SIGNATURES: &[&str] = &[
    "[y/n]",
    "(y/n)",
    "yes/no",
    "continue?",
    "proceed?",
    "are you sure",
];

/// Credential signatures.
const CREDENTIAL_SIGNATURES: &[&str] =
    &["password", "passphrase", "passwd", "enter pin", "api key"];

/// TTY-readiness signatures.
const TTY_SIGNATURES: &[&str] = &["press any key", "waiting for terminal", "tty is not ready"];

impl PromptClassifier {
    /// A classifier.
    pub const fn new() -> Self {
        Self
    }

    /// Classify an observation, or return `None` when no prompt is present.
    pub fn classify(
        &self,
        observation: &PromptObservation,
    ) -> Option<InteractivePromptClassification> {
        let tail = observation.output_tail.to_lowercase();
        let captured_prompt = observation.output_tail.trim().to_owned();

        for signature in CREDENTIAL_SIGNATURES {
            if tail.contains(*signature) {
                return Some(self.classified(
                    InteractivePromptClass::Credential,
                    signature,
                    &captured_prompt,
                ));
            }
        }
        for signature in CONFIRMATION_SIGNATURES {
            if tail.contains(*signature) {
                return Some(self.classified(
                    InteractivePromptClass::Confirmation,
                    signature,
                    &captured_prompt,
                ));
            }
        }
        for signature in TTY_SIGNATURES {
            if tail.contains(*signature) {
                return Some(self.classified(
                    InteractivePromptClass::TtyReadiness,
                    signature,
                    &captured_prompt,
                ));
            }
        }
        if observation.process_waiting_on_input && !observation.stdin_ready {
            return Some(InteractivePromptClassification {
                class: InteractivePromptClass::StdinBlocking,
                matched_signature: "stdin not ready while the process waits on input".to_owned(),
                captured_prompt,
            });
        }
        None
    }

    fn classified(
        &self,
        class: InteractivePromptClass,
        signature: &str,
        captured_prompt: &str,
    ) -> InteractivePromptClassification {
        InteractivePromptClassification {
            class,
            matched_signature: (*signature).to_owned(),
            captured_prompt: captured_prompt.to_owned(),
        }
    }
}

/// One prompt class a task policy declares safe, with the response to type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafePromptDeclaration {
    /// The declared-safe class.
    pub class: InteractivePromptClass,
    /// The exact response written to stdin.
    pub response: String,
}

/// A typed refusal when declaring a safe prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptPolicyError {
    /// A credential prompt can never be declared safe.
    CredentialPromptIsNeverSafe,
    /// The declared response is empty.
    EmptyResponse {
        /// The class being declared.
        class: InteractivePromptClass,
    },
}

impl fmt::Display for PromptPolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CredentialPromptIsNeverSafe => {
                f.write_str("a credential prompt is never safe to answer")
            }
            Self::EmptyResponse { class } => write!(f, "the {class} response is empty"),
        }
    }
}

impl Error for PromptPolicyError {}

/// The unattended prompt policy of one task (TA §11.4; BS §23.7).
///
/// The policy is a set of explicit declarations, never inferred from shell
/// output. It holds no permission authority: answering a declared safe prompt
/// is a terminal action, and a prompt it does not declare is terminated
/// safely rather than guessed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TerminalPromptPolicy {
    declarations: Vec<SafePromptDeclaration>,
}

impl TerminalPromptPolicy {
    /// A policy that declares no prompt safe.
    pub fn new() -> Self {
        Self::default()
    }

    /// Declare one prompt class safe with its exact response.
    ///
    /// A credential class is refused: no task policy can make it safe.
    pub fn declare_safe_prompt(
        mut self,
        class: InteractivePromptClass,
        response: impl Into<String>,
    ) -> Result<Self, PromptPolicyError> {
        if class.is_never_auto_answerable() {
            return Err(PromptPolicyError::CredentialPromptIsNeverSafe);
        }
        let response = response.into();
        if response.trim().is_empty() {
            return Err(PromptPolicyError::EmptyResponse { class });
        }
        self.declarations
            .push(SafePromptDeclaration { class, response });
        Ok(self)
    }

    /// Every declaration, in order.
    pub fn declarations(&self) -> &[SafePromptDeclaration] {
        &self.declarations
    }

    /// The declared response for one class.
    pub fn safe_response(&self, class: InteractivePromptClass) -> Option<&str> {
        self.declarations
            .iter()
            .find(|declaration| declaration.class == class)
            .map(|declaration| declaration.response.as_str())
    }

    /// Decide what to do with one classified prompt.
    pub fn decide(&self, classification: &InteractivePromptClassification) -> PromptDecision {
        if let Some(response) = self.safe_response(classification.class) {
            return PromptDecision::Answer {
                class: classification.class,
                response: response.to_owned(),
            };
        }
        PromptDecision::TerminateSafely {
            class: classification.class,
            captured_prompt: classification.captured_prompt.clone(),
            requires_decision: true,
        }
    }
}

/// The policy answer to one interactive prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptDecision {
    /// Type the declared response.
    Answer {
        /// The prompt class.
        class: InteractivePromptClass,
        /// The exact response.
        response: String,
    },
    /// Stop the command safely, capture the prompt, and require a decision.
    TerminateSafely {
        /// The prompt class.
        class: InteractivePromptClass,
        /// The captured prompt text.
        captured_prompt: String,
        /// Whether the task now requires a decision.
        requires_decision: bool,
    },
}

impl PromptDecision {
    /// Whether the decision answers the prompt.
    pub fn is_answer(&self) -> bool {
        matches!(self, Self::Answer { .. })
    }

    /// Whether the decision requires a task-level decision.
    pub fn requires_decision(&self) -> bool {
        match self {
            Self::Answer { .. } => false,
            Self::TerminateSafely {
                requires_decision, ..
            } => *requires_decision,
        }
    }
}

/// A long-running process kind that must be registered rather than treated as
/// a hung command (TA §11.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LongRunningProcessKind {
    /// A development server.
    DevServer,
    /// An Android emulator.
    Emulator,
}

impl LongRunningProcessKind {
    /// Every kind.
    pub const ALL: [Self; 2] = [Self::DevServer, Self::Emulator];

    /// The canonical token.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DevServer => "DEV_SERVER",
            Self::Emulator => "EMULATOR",
        }
    }
}

/// What is observed about one terminal process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessObservation {
    /// Milliseconds since the last output.
    pub last_output_age_ms: u64,
    /// The long-running registration, when the process has one.
    pub registered: Option<LongRunningProcessKind>,
    /// Whether the process is waiting on input.
    pub waiting_for_input: bool,
}

/// The activity class of a terminal process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProcessActivityClass {
    /// Output arrived within the stall window.
    OutputActive,
    /// The process is waiting on input; prompt policy applies.
    InputWaiting,
    /// The process is a registered long-running process.
    RegisteredLongRunning(LongRunningProcessKind),
    /// No output within the window and no registration.
    Inactive,
}

/// Classify terminal process activity without mistaking a registered
/// long-running process for a hung command (TA §11.4).
///
/// A process waiting on input is `InputWaiting` first: a prompt is handled by
/// [`TerminalPromptPolicy`], not by a liveness verdict. A registered dev server
/// or emulator is never `Inactive`. Whether an `Inactive` process is stalled or
/// hung is `SupervisorLifecycle`'s decision (TA §57.4), not this classifier's.
pub fn classify_process_activity(
    observation: &ProcessObservation,
    stall_window_ms: u64,
) -> ProcessActivityClass {
    if observation.waiting_for_input {
        return ProcessActivityClass::InputWaiting;
    }
    if let Some(kind) = observation.registered {
        return ProcessActivityClass::RegisteredLongRunning(kind);
    }
    if observation.last_output_age_ms <= stall_window_ms {
        ProcessActivityClass::OutputActive
    } else {
        ProcessActivityClass::Inactive
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_class_set_is_closed_at_four() {
        assert_eq!(InteractivePromptClass::ALL.len(), 4);
        let tokens: Vec<_> = InteractivePromptClass::ALL
            .into_iter()
            .map(InteractivePromptClass::as_str)
            .collect();
        assert_eq!(
            tokens,
            vec![
                "CREDENTIAL",
                "CONFIRMATION",
                "TTY_READINESS",
                "STDIN_BLOCKING"
            ]
        );
        for class in InteractivePromptClass::ALL {
            assert_eq!(
                class.is_never_auto_answerable(),
                class == InteractivePromptClass::Credential
            );
        }
    }

    #[test]
    fn classifier_matches_each_closed_class() {
        let classifier = PromptClassifier::new();
        let credential = classifier
            .classify(&PromptObservation::new("[sudo] password for dev:"))
            .unwrap();
        assert_eq!(credential.class, InteractivePromptClass::Credential);
        assert_eq!(credential.matched_signature, "password");

        let confirmation = classifier
            .classify(&PromptObservation::new("Overwrite the file? [y/N]"))
            .unwrap();
        assert_eq!(confirmation.class, InteractivePromptClass::Confirmation);

        let tty = classifier
            .classify(&PromptObservation::new("Press any key to continue"))
            .unwrap();
        assert_eq!(tty.class, InteractivePromptClass::TtyReadiness);

        let blocking = classifier
            .classify(&PromptObservation {
                output_tail: "reading from stdin".to_owned(),
                stdin_ready: false,
                process_waiting_on_input: true,
            })
            .unwrap();
        assert_eq!(blocking.class, InteractivePromptClass::StdinBlocking);
    }

    #[test]
    fn classifier_returns_none_without_a_prompt() {
        let classifier = PromptClassifier::new();
        assert_eq!(
            classifier.classify(&PromptObservation::new("BUILD SUCCESSFUL")),
            None
        );
        // Waiting on input with ready stdin is not a blocking read.
        assert_eq!(
            classifier.classify(&PromptObservation {
                output_tail: String::new(),
                stdin_ready: true,
                process_waiting_on_input: true,
            }),
            None
        );
    }

    #[test]
    fn credential_classification_wins_over_confirmation() {
        let classifier = PromptClassifier::new();
        let classification = classifier
            .classify(&PromptObservation::new(
                "Password: are you sure you want to continue? [y/n]",
            ))
            .unwrap();
        assert_eq!(classification.class, InteractivePromptClass::Credential);
    }

    #[test]
    fn a_declared_safe_prompt_is_answered() {
        let policy = TerminalPromptPolicy::new()
            .declare_safe_prompt(InteractivePromptClass::Confirmation, "y")
            .unwrap();
        let classification = InteractivePromptClassification {
            class: InteractivePromptClass::Confirmation,
            matched_signature: "continue?".to_owned(),
            captured_prompt: "Continue? [y/n]".to_owned(),
        };
        assert_eq!(
            policy.decide(&classification),
            PromptDecision::Answer {
                class: InteractivePromptClass::Confirmation,
                response: "y".to_owned()
            }
        );
        assert!(!policy.decide(&classification).requires_decision());
    }

    #[test]
    fn an_undeclared_prompt_terminates_safely_and_requires_a_decision() {
        let policy = TerminalPromptPolicy::new();
        let classification = InteractivePromptClassification {
            class: InteractivePromptClass::TtyReadiness,
            matched_signature: "press any key".to_owned(),
            captured_prompt: "Press any key".to_owned(),
        };
        let decision = policy.decide(&classification);
        assert_eq!(
            decision,
            PromptDecision::TerminateSafely {
                class: InteractivePromptClass::TtyReadiness,
                captured_prompt: "Press any key".to_owned(),
                requires_decision: true
            }
        );
        assert!(decision.requires_decision());
        assert!(!decision.is_answer());
    }

    #[test]
    fn a_credential_prompt_can_never_be_declared_safe() {
        assert_eq!(
            TerminalPromptPolicy::new()
                .declare_safe_prompt(InteractivePromptClass::Credential, "hunter2"),
            Err(PromptPolicyError::CredentialPromptIsNeverSafe)
        );
    }

    #[test]
    fn an_empty_response_is_refused() {
        assert_eq!(
            TerminalPromptPolicy::new()
                .declare_safe_prompt(InteractivePromptClass::Confirmation, "   "),
            Err(PromptPolicyError::EmptyResponse {
                class: InteractivePromptClass::Confirmation
            })
        );
    }

    #[test]
    fn registered_long_running_processes_are_not_inactive() {
        for kind in LongRunningProcessKind::ALL {
            let observation = ProcessObservation {
                last_output_age_ms: u64::MAX,
                registered: Some(kind),
                waiting_for_input: false,
            };
            assert_eq!(
                classify_process_activity(&observation, 300_000),
                ProcessActivityClass::RegisteredLongRunning(kind)
            );
        }
        assert_eq!(
            classify_process_activity(
                &ProcessObservation {
                    last_output_age_ms: 10,
                    registered: None,
                    waiting_for_input: false
                },
                300_000
            ),
            ProcessActivityClass::OutputActive
        );
        assert_eq!(
            classify_process_activity(
                &ProcessObservation {
                    last_output_age_ms: 300_001,
                    registered: None,
                    waiting_for_input: false
                },
                300_000
            ),
            ProcessActivityClass::Inactive
        );
    }

    #[test]
    fn waiting_for_input_takes_precedence_over_liveness() {
        let observation = ProcessObservation {
            last_output_age_ms: u64::MAX,
            registered: Some(LongRunningProcessKind::DevServer),
            waiting_for_input: true,
        };
        assert_eq!(
            classify_process_activity(&observation, 300_000),
            ProcessActivityClass::InputWaiting
        );
    }
}
