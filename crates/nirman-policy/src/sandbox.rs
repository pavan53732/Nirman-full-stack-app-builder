//! The five sandbox profiles of build spec §26.5 (technical architecture §9.1).

use crate::error::PolicyError;
use std::cmp::Ordering;
use std::fmt;

/// The five sandbox profiles. Exactly these five exist; a sixth profile is a
/// change to build spec §26.5, not a runtime addition.
///
/// The variants are declared in the canonical order of the §26.5 table, from
/// least to most restrictive. [`SandboxProfile::RestrictedProcess`] is the
/// default for autonomous execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SandboxProfile {
    /// User process with workspace and command policy.
    TrustedLocal,
    /// Windows job object, restricted token, controlled environment, and
    /// workspace-only paths. The autonomous default.
    RestrictedProcess,
    /// Restricted token, isolated workspace ACLs, filtered environment, strict
    /// Job Object limits, and a disposable emulator snapshot.
    HighRiskRestrictedProcess,
    /// Temporary, fully isolated environment destroyed after use; no access to
    /// the durable workspace, credentials, or host state.
    DisposableIsolated,
    /// No write access and no arbitrary process execution.
    ReviewOnly,
}

impl SandboxProfile {
    /// Every profile, in canonical (least to most restrictive) order.
    pub const ALL: [Self; 5] = [
        Self::TrustedLocal,
        Self::RestrictedProcess,
        Self::HighRiskRestrictedProcess,
        Self::DisposableIsolated,
        Self::ReviewOnly,
    ];

    /// The profile used for autonomous execution (build spec §26.5).
    pub const AUTONOMOUS_DEFAULT: Self = Self::RestrictedProcess;

    /// The canonical profile name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TrustedLocal => "TrustedLocal",
            Self::RestrictedProcess => "RestrictedProcess",
            Self::HighRiskRestrictedProcess => "HighRiskRestrictedProcess",
            Self::DisposableIsolated => "DisposableIsolated",
            Self::ReviewOnly => "ReviewOnly",
        }
    }

    /// The isolation rank. Higher is more restrictive.
    ///
    /// The rank is the position of the profile in the canonical table of build
    /// spec §26.5, which lists exactly five profiles from least to most
    /// restrictive (technical architecture §9.1 restates the same set). The
    /// order is total: every profile has a distinct rank, so any two profiles
    /// are comparable and a profile change always has a definite direction.
    ///
    /// It is a total order over isolation strength, not a capability lattice:
    /// the profiles restrict different things (process execution, durable
    /// workspace access, network, credentials), so two profiles can each
    /// restrict something the other permits (a disposable environment has no
    /// durable workspace access, while a review-only profile has no process
    /// execution). Because the specification fixes the order, the rank is
    /// nevertheless the authoritative comparison for a profile change: a
    /// worker may move to a profile of equal or higher rank and never to one
    /// of lower rank.
    #[must_use]
    pub const fn restrictiveness(self) -> u8 {
        match self {
            Self::TrustedLocal => 0,
            Self::RestrictedProcess => 1,
            Self::HighRiskRestrictedProcess => 2,
            Self::DisposableIsolated => 3,
            Self::ReviewOnly => 4,
        }
    }

    /// Whether `self` is at most as restrictive as `other`.
    #[must_use]
    pub const fn is_at_most_as_restrictive(self, other: Self) -> bool {
        self.restrictiveness() <= other.restrictiveness()
    }

    /// Whether `self` is at least as restrictive as `other`.
    #[must_use]
    pub const fn is_at_least_as_restrictive(self, other: Self) -> bool {
        self.restrictiveness() >= other.restrictiveness()
    }

    /// Requests a transition to `target`, returning the profile that would be
    /// in effect.
    ///
    /// A worker must not be able to switch itself to a weaker profile
    /// (technical architecture §9.1), so a target of lower rank, which
    /// restricts less, is refused with [`PolicyError::ProfileDowngradeDenied`].
    /// Equal and stronger targets are returned unchanged.
    pub fn weaken(self, target: Self) -> Result<Self, PolicyError> {
        if target.is_at_least_as_restrictive(self) {
            Ok(target)
        } else {
            Err(PolicyError::ProfileDowngradeDenied {
                current: self,
                requested: target,
            })
        }
    }
}

impl Ord for SandboxProfile {
    fn cmp(&self, other: &Self) -> Ordering {
        self.restrictiveness().cmp(&other.restrictiveness())
    }
}

impl PartialOrd for SandboxProfile {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for SandboxProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::SandboxProfile;
    use crate::error::PolicyError;

    #[test]
    fn exactly_five_profiles_with_unique_names() {
        assert_eq!(SandboxProfile::ALL.len(), 5);
        for (index, profile) in SandboxProfile::ALL.iter().enumerate() {
            assert!(
                !SandboxProfile::ALL[..index].contains(profile),
                "duplicate profile {profile}"
            );
        }
    }

    #[test]
    fn autonomous_default_is_restricted_process() {
        assert_eq!(
            SandboxProfile::AUTONOMOUS_DEFAULT,
            SandboxProfile::RestrictedProcess
        );
    }

    #[test]
    fn canonical_order_is_strictly_increasing() {
        let ranks: Vec<u8> = SandboxProfile::ALL
            .iter()
            .map(|profile| profile.restrictiveness())
            .collect();
        assert_eq!(ranks, vec![0, 1, 2, 3, 4]);
        for window in SandboxProfile::ALL.windows(2) {
            assert!(window[0] < window[1], "{} < {}", window[0], window[1]);
        }
    }

    #[test]
    fn comparisons_agree_with_rank() {
        let trusted = SandboxProfile::TrustedLocal;
        let restricted = SandboxProfile::RestrictedProcess;
        let review = SandboxProfile::ReviewOnly;
        assert!(trusted.is_at_most_as_restrictive(restricted));
        assert!(!restricted.is_at_most_as_restrictive(trusted));
        assert!(review.is_at_least_as_restrictive(restricted));
        assert!(restricted.is_at_most_as_restrictive(restricted));
        for profile in SandboxProfile::ALL {
            assert!(profile.is_at_most_as_restrictive(profile));
            assert!(profile.is_at_least_as_restrictive(profile));
        }
    }

    #[test]
    fn a_worker_cannot_weaken_its_profile() {
        let current = SandboxProfile::RestrictedProcess;
        assert_eq!(
            current.weaken(SandboxProfile::TrustedLocal),
            Err(PolicyError::ProfileDowngradeDenied {
                current,
                requested: SandboxProfile::TrustedLocal,
            })
        );
        assert_eq!(
            current.weaken(SandboxProfile::HighRiskRestrictedProcess),
            Ok(SandboxProfile::HighRiskRestrictedProcess)
        );
        assert_eq!(current.weaken(current), Ok(current));
    }

    #[test]
    fn the_most_restrictive_profile_cannot_weaken_anywhere() {
        let review = SandboxProfile::ReviewOnly;
        for target in SandboxProfile::ALL {
            if target == review {
                assert_eq!(review.weaken(target), Ok(review));
            } else {
                assert!(review.weaken(target).is_err(), "weakened to {target}");
            }
        }
    }

    #[test]
    fn the_least_restrictive_profile_can_move_everywhere() {
        let trusted = SandboxProfile::TrustedLocal;
        for target in SandboxProfile::ALL {
            assert_eq!(trusted.weaken(target), Ok(target));
        }
    }

    #[test]
    fn every_transition_is_decided_by_the_total_order() {
        for current in SandboxProfile::ALL {
            for target in SandboxProfile::ALL {
                let expected = if target.restrictiveness() >= current.restrictiveness() {
                    Ok(target)
                } else {
                    Err(PolicyError::ProfileDowngradeDenied {
                        current,
                        requested: target,
                    })
                };
                assert_eq!(current.weaken(target), expected, "{current} -> {target}");
            }
        }
    }

    #[test]
    fn the_rank_is_a_total_order() {
        use std::cmp::Ordering;
        for left in SandboxProfile::ALL {
            for right in SandboxProfile::ALL {
                assert_eq!(
                    left.cmp(&right) == Ordering::Equal,
                    left == right,
                    "{left} vs {right}"
                );
                assert_eq!(
                    left.cmp(&right),
                    right.cmp(&left).reverse(),
                    "{left} vs {right}"
                );
                assert_eq!(left.partial_cmp(&right), Some(left.cmp(&right)));
            }
        }
    }

    #[test]
    fn a_profile_that_restricts_less_is_refused_even_when_it_adds_a_capability() {
        // DisposableIsolated has no durable workspace access; HighRisk has a
        // workspace but weaker overall isolation. The rank refuses the move.
        assert!(matches!(
            SandboxProfile::DisposableIsolated.weaken(SandboxProfile::HighRiskRestrictedProcess),
            Err(PolicyError::ProfileDowngradeDenied { .. })
        ));
    }
}
