//! The four risk classes of build spec §23.7 (technical architecture §44.3.1).

use std::fmt;

/// The ordered risk class assigned to an action before the allow/ask/deny
/// decision. Higher is more risky.
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RiskClass {
    /// Ordinary, reversible project work.
    ROUTINE,
    /// Needs review but is not privileged.
    REVIEWABLE,
    /// Touches authority or resources outside ordinary project work.
    PRIVILEGED,
    /// Destructive or otherwise hard-gated; never allowed without approval.
    HARD_GATED,
}

impl RiskClass {
    /// Every risk class, in increasing severity.
    pub const ALL: [Self; 4] = [
        Self::ROUTINE,
        Self::REVIEWABLE,
        Self::PRIVILEGED,
        Self::HARD_GATED,
    ];

    /// The canonical risk-class name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ROUTINE => "ROUTINE",
            Self::REVIEWABLE => "REVIEWABLE",
            Self::PRIVILEGED => "PRIVILEGED",
            Self::HARD_GATED => "HARD_GATED",
        }
    }

    /// The severity rank. Higher is more risky.
    #[must_use]
    pub const fn severity(self) -> u8 {
        match self {
            Self::ROUTINE => 0,
            Self::REVIEWABLE => 1,
            Self::PRIVILEGED => 2,
            Self::HARD_GATED => 3,
        }
    }

    /// Whether `self` is at least as risky as `other`.
    #[must_use]
    pub const fn is_at_least(self, other: Self) -> bool {
        self.severity() >= other.severity()
    }

    /// The larger of the two classes.
    #[must_use]
    pub const fn max(self, other: Self) -> Self {
        if self.severity() >= other.severity() {
            self
        } else {
            other
        }
    }
}

impl fmt::Display for RiskClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::RiskClass;

    #[test]
    fn exactly_four_classes_in_severity_order() {
        assert_eq!(RiskClass::ALL.len(), 4);
        let ranks: Vec<u8> = RiskClass::ALL.iter().map(|risk| risk.severity()).collect();
        assert_eq!(ranks, vec![0, 1, 2, 3]);
        assert_eq!(RiskClass::ALL[3], RiskClass::HARD_GATED);
    }

    #[test]
    fn max_keeps_the_more_risky_class() {
        assert_eq!(
            RiskClass::ROUTINE.max(RiskClass::PRIVILEGED),
            RiskClass::PRIVILEGED
        );
        assert_eq!(
            RiskClass::HARD_GATED.max(RiskClass::REVIEWABLE),
            RiskClass::HARD_GATED
        );
        assert_eq!(
            RiskClass::REVIEWABLE.max(RiskClass::REVIEWABLE),
            RiskClass::REVIEWABLE
        );
    }

    #[test]
    fn ordering_predicate_matches_severity() {
        assert!(RiskClass::HARD_GATED.is_at_least(RiskClass::ROUTINE));
        assert!(!RiskClass::ROUTINE.is_at_least(RiskClass::REVIEWABLE));
        assert!(RiskClass::PRIVILEGED.is_at_least(RiskClass::PRIVILEGED));
    }
}
