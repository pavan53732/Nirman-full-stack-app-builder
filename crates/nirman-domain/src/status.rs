//! The assurance vocabulary of M19 (build spec §5.7.2).
//!
//! Assurance is one separate state dimension: it MUST NOT be represented by
//! an overloaded status field or inferred from model text. A model summary
//! alone can never raise assurance to `VERIFIED` or `CERTIFIED`; the evidence
//! authority owns that decision.

token_enum! {
    /// `AssuranceState` (build spec §5.7.2).
    pub enum AssuranceState {
        /// No observation exists.
        Unknown => "UNKNOWN",
        /// Predicted, not observed.
        Predicted => "PREDICTED",
        /// Simulated, not observed.
        Simulated => "SIMULATED",
        /// Observed in a real execution.
        Observed => "OBSERVED",
        /// Verified against requirements.
        Verified => "VERIFIED",
        /// Certified by the certification decision.
        Certified => "CERTIFIED",
        /// A dependency changed; the prior value is stale.
        Stale => "STALE",
        /// Retired by a dependency invalidation.
        Invalidated => "INVALIDATED",
    }
}

impl AssuranceState {
    /// Whether the state is backed by a real observation rather than a
    /// prediction or simulation.
    pub fn is_observed_or_better(self) -> bool {
        matches!(self, Self::Observed | Self::Verified | Self::Certified)
    }

    /// Whether the state has been retired by dependency invalidation.
    pub fn is_retired(self) -> bool {
        matches!(self, Self::Stale | Self::Invalidated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assurance_tokens_are_exact() {
        assert_eq!(AssuranceState::ALL.len(), 8);
        assert_eq!(AssuranceState::Observed.as_str(), "OBSERVED");
        assert_eq!(
            AssuranceState::parse("INVALIDATED"),
            Some(AssuranceState::Invalidated)
        );
    }

    #[test]
    fn predictions_are_not_observations() {
        assert!(!AssuranceState::Predicted.is_observed_or_better());
        assert!(!AssuranceState::Simulated.is_observed_or_better());
        assert!(AssuranceState::Observed.is_observed_or_better());
        assert!(AssuranceState::Stale.is_retired());
    }
}
