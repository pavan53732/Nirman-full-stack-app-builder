//! Preview truth labels (build spec §69.3) and their monotonic promotion rules.

/// The preview labels fixed by build spec §69.3.
///
/// Every preview state must carry one of these labels. The forward observation
/// chain is `Predicted → Simulated → Requested → Observed → Verified`;
/// `Stale` and `Invalidated` are terminal labels for a preview revision.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PreviewLabel {
    /// Not yet built.
    #[default]
    Predicted,
    /// Rendered without the real runtime.
    Simulated,
    /// Asked for, not yet observed.
    Requested,
    /// Observed on the running runtime.
    Observed,
    /// Observed and validated against the requirement.
    Verified,
    /// A dependency changed.
    Stale,
    /// Superseded or invalidated.
    Invalidated,
}

impl PreviewLabel {
    /// Position on the forward observation chain, or `None` for a terminal
    /// label.
    #[must_use]
    pub fn rank(self) -> Option<u8> {
        match self {
            Self::Predicted => Some(0),
            Self::Simulated => Some(1),
            Self::Requested => Some(2),
            Self::Observed => Some(3),
            Self::Verified => Some(4),
            Self::Stale | Self::Invalidated => None,
        }
    }

    /// Whether this label is terminal for its preview revision.
    ///
    /// A terminal label is absorbing: no later event for the same revision can
    /// move it back onto the forward chain.
    #[must_use]
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Stale | Self::Invalidated)
    }

    /// Whether a projection may move from this label to `next`.
    ///
    /// The rules are monotonic:
    /// - repeating the same label is an idempotent no-op;
    /// - a terminal label is absorbing: it never moves to any other label, not
    ///   even the other terminal one;
    /// - `Stale` and `Invalidated` may be entered from any non-terminal label
    ///   (invalidation wins);
    /// - `Verified` is never reachable here because only the promotion gate may
    ///   confer it;
    /// - otherwise the target must rank strictly higher.
    #[must_use]
    pub fn can_advance_to(self, next: Self) -> bool {
        if next == self {
            return true;
        }
        if self.is_terminal() {
            return false;
        }
        if matches!(next, Self::Stale | Self::Invalidated) {
            return true;
        }
        if next == Self::Verified {
            return false;
        }
        match (self.rank(), next.rank()) {
            (Some(current), Some(target)) => target > current,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PreviewLabel;

    #[test]
    fn forward_chain_is_monotonic() {
        assert!(PreviewLabel::Predicted.can_advance_to(PreviewLabel::Simulated));
        assert!(PreviewLabel::Simulated.can_advance_to(PreviewLabel::Requested));
        assert!(PreviewLabel::Requested.can_advance_to(PreviewLabel::Observed));
        assert!(!PreviewLabel::Observed.can_advance_to(PreviewLabel::Requested));
        assert!(PreviewLabel::Predicted.can_advance_to(PreviewLabel::Predicted));
    }

    #[test]
    fn verification_is_gate_only() {
        assert!(!PreviewLabel::Observed.can_advance_to(PreviewLabel::Verified));
        assert!(!PreviewLabel::Predicted.can_advance_to(PreviewLabel::Verified));
    }

    #[test]
    fn invalidation_always_wins_and_is_absorbing() {
        for label in [
            PreviewLabel::Predicted,
            PreviewLabel::Simulated,
            PreviewLabel::Requested,
            PreviewLabel::Observed,
            PreviewLabel::Verified,
        ] {
            assert!(label.can_advance_to(PreviewLabel::Stale));
            assert!(label.can_advance_to(PreviewLabel::Invalidated));
        }
        assert!(!PreviewLabel::Stale.can_advance_to(PreviewLabel::Observed));
        assert!(!PreviewLabel::Invalidated.can_advance_to(PreviewLabel::Requested));
        assert!(PreviewLabel::Stale.can_advance_to(PreviewLabel::Stale));
    }

    #[test]
    fn terminal_labels_are_absorbing_even_against_each_other() {
        assert!(!PreviewLabel::Invalidated.can_advance_to(PreviewLabel::Stale));
        assert!(!PreviewLabel::Stale.can_advance_to(PreviewLabel::Invalidated));
        assert!(PreviewLabel::Invalidated.can_advance_to(PreviewLabel::Invalidated));
        assert!(PreviewLabel::Stale.can_advance_to(PreviewLabel::Stale));
    }
}
