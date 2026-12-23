//! `ContextCapacityPlanner` (TA §59.1, §59.6 step 7).
//!
//! The planner fits a selected context representation to a provider's
//! *declared physical context capacity*. That capacity is a technical
//! constraint, not a usage budget: the planner never consults token, request,
//! monetary, reasoning, or elapsed-time telemetry, and it never throttles,
//! pauses, or fails work because of it (ADR-218, BS §72).
//!
//! The only permitted reduction is the fidelity chain
//! `EXACT → STRUCTURAL → SEMANTIC → SUMMARY`, followed by omission, applied
//! only to non-essential, non-required items in a deterministic order:
//! historical items first, then supporting, then active; within a partition by
//! ascending item id. Required context and essential items (mutation targets,
//! interfaces, acceptance evidence, required constraints) are never reduced or
//! omitted (BS §53.3, TA §59.3).

use crate::fidelity::Fidelity;
use crate::item::{ContextItemRef, ContextRole};
use nirman_domain::provider::{AttentionProfileSource, AttentionReliabilityProfile};

/// A provider's declared physical context capacity, in context units.
///
/// The newtype makes the meaning explicit at every call site: a capacity to
/// fit against, never a budget to enforce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct DeclaredContextCapacity(u64);

impl DeclaredContextCapacity {
    /// Declare a capacity in context units.
    pub const fn new(units: u64) -> Self {
        Self(units)
    }

    /// The declared capacity.
    pub const fn units(self) -> u64 {
        self.0
    }
}

/// One provider's declared physical context capacity.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProviderContextCapacity {
    /// The provider profile identity.
    pub provider_profile_id: String,
    /// Its declared capacity.
    pub capacity: DeclaredContextCapacity,
}

impl ProviderContextCapacity {
    /// A provider capacity.
    pub fn new(provider_profile_id: impl Into<String>, capacity: DeclaredContextCapacity) -> Self {
        Self {
            provider_profile_id: provider_profile_id.into(),
            capacity,
        }
    }
}

/// The outcome of choosing a provider capacity for a required size.
///
/// Neither outcome is a usage control: `Insufficient` reports that retrieval
/// or fidelity reduction must adapt the request, never that work may be
/// abandoned (ADR-218).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapacityAdmission {
    /// At least one provider can hold the required size.
    Sufficient {
        /// The selected provider.
        provider_profile_id: String,
        /// Its capacity.
        capacity_units: u64,
    },
    /// No provider can hold the required size.
    Insufficient {
        /// The largest available provider.
        provider_profile_id: String,
        /// Its capacity.
        capacity_units: u64,
        /// The required size.
        required_units: u64,
        /// How much capacity is missing.
        shortfall_units: u64,
    },
}

impl CapacityAdmission {
    /// Whether a provider can hold the request.
    pub const fn is_sufficient(&self) -> bool {
        matches!(self, Self::Sufficient { .. })
    }

    /// The selected provider's capacity.
    pub const fn capacity_units(&self) -> u64 {
        match self {
            Self::Sufficient { capacity_units, .. } | Self::Insufficient { capacity_units, .. } => {
                *capacity_units
            }
        }
    }
}

/// Choose the smallest provider capacity that can hold `required_units`.
///
/// Deterministic tie-breaking: smallest sufficient capacity, then provider
/// profile id. When none is sufficient, the largest capacity is reported as
/// [`CapacityAdmission::Insufficient`] with the shortfall, so the caller can
/// fall back to retrieval or fidelity reduction instead of truncating.
pub fn select_provider_capacity(
    required_units: u64,
    providers: &[ProviderContextCapacity],
) -> Option<CapacityAdmission> {
    if providers.is_empty() {
        return None;
    }
    let mut sufficient: Vec<&ProviderContextCapacity> = providers
        .iter()
        .filter(|provider| provider.capacity.units() >= required_units)
        .collect();
    sufficient.sort_by(|left, right| {
        (left.capacity.units(), left.provider_profile_id.as_str())
            .cmp(&(right.capacity.units(), right.provider_profile_id.as_str()))
    });
    if let Some(provider) = sufficient.first() {
        return Some(CapacityAdmission::Sufficient {
            provider_profile_id: provider.provider_profile_id.clone(),
            capacity_units: provider.capacity.units(),
        });
    }
    let mut largest: Vec<&ProviderContextCapacity> = providers.iter().collect();
    largest.sort_by(|left, right| {
        right
            .capacity
            .units()
            .cmp(&left.capacity.units())
            .then_with(|| left.provider_profile_id.cmp(&right.provider_profile_id))
    });
    let provider = largest[0];
    Some(CapacityAdmission::Insufficient {
        provider_profile_id: provider.provider_profile_id.clone(),
        capacity_units: provider.capacity.units(),
        required_units,
        shortfall_units: required_units.saturating_sub(provider.capacity.units()),
    })
}

/// Select a provider model whose measured attention profile satisfies a DENSE
/// step of `required_dense_units` context units (BS §53.4 fallback step 3).
///
/// Only a measured profile (`PROBED` or `LEARNED`) with a
/// `reliableLiteralSpanTokens` at least as large as the required DENSE size
/// satisfies the step; `UNPROFILED` and `DECLARED` metadata are not evidence
/// (BS §53.11). Deterministic tie-break: the smallest sufficient measured
/// span, then the largest declared capacity, then the provider profile id.
pub fn select_provider_for_dense_units(
    required_dense_units: u64,
    profiles: &[AttentionReliabilityProfile],
) -> Option<&AttentionReliabilityProfile> {
    let mut eligible: Vec<&AttentionReliabilityProfile> = profiles
        .iter()
        .filter(|profile| {
            matches!(
                profile.source,
                AttentionProfileSource::Probed | AttentionProfileSource::Learned
            )
        })
        .filter(|profile| {
            profile
                .reliable_literal_span_tokens
                .is_some_and(|span| span as u64 >= required_dense_units)
        })
        .collect();
    eligible.sort_by(|left, right| {
        left.reliable_literal_span_tokens
            .cmp(&right.reliable_literal_span_tokens)
            .then_with(|| {
                right
                    .declared_context_tokens
                    .cmp(&left.declared_context_tokens)
            })
            .then_with(|| left.provider_profile_id.cmp(&right.provider_profile_id))
    });
    eligible.first().copied()
}

/// Whether an item is projected into the DENSE precision block (BS §53.11).
///
/// Required and active items, and any protected item in another partition,
/// are placed dense by [`crate::package::plan_placement`], so the capacity
/// planner bounds them by the measured reliable recall span, never the SPARSE
/// breadth block.
fn is_dense_item(item: &ContextItemRef) -> bool {
    if item.role == ContextRole::Excluded {
        return false;
    }
    matches!(item.role, ContextRole::Required | ContextRole::Active) || item.is_protected()
}

/// Why an item was omitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OmissionReason {
    /// The item was reduced to `SUMMARY` and still did not fit.
    #[default]
    Capacity,
}

impl OmissionReason {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Capacity => "CAPACITY",
        }
    }
}

/// One item omitted by capacity fit.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OmittedItem {
    /// The omitted item.
    pub item_id: String,
    /// The fidelity it held when omitted.
    pub fidelity: Fidelity,
    /// The context units it occupied.
    pub units: u64,
    /// Why it was omitted.
    pub reason: OmissionReason,
}

/// One fidelity reduction applied by capacity fit.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FidelityReduction {
    /// The reduced item.
    pub item_id: String,
    /// Fidelity before the reduction.
    pub from: Fidelity,
    /// Fidelity after the reduction.
    pub to: Fidelity,
    /// Context units before the reduction.
    pub units_before: u64,
    /// Context units after the reduction.
    pub units_after: u64,
}

/// The capacity allocation recorded in the package.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CapacityAllocation {
    /// The provider's declared capacity, when one was supplied.
    pub declared_capacity_units: Option<u64>,
    /// Units held by required context.
    pub required_units: u64,
    /// Units held by the included items after fit.
    pub used_units: u64,
    /// Whether required context alone (or the irreducible remainder) exceeds
    /// the declared capacity. This is recorded, never raised as an error and
    /// never used to pause or fail work.
    pub exceeded: bool,
    /// Fidelity reductions applied, in application order.
    pub reductions: Vec<FidelityReduction>,
}

/// One item after capacity fit.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlannedItem {
    /// The item.
    pub item_id: String,
    /// Its final fidelity.
    pub fidelity: Fidelity,
    /// Its final context units.
    pub units: u64,
}

/// The result of one capacity-fit pass.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CapacityPlan {
    /// Included items, in input order.
    pub items: Vec<PlannedItem>,
    /// Omitted items, in omission order.
    pub omitted: Vec<OmittedItem>,
    /// The recorded allocation.
    pub allocation: CapacityAllocation,
}

/// Fits context items to a declared physical context capacity.
///
/// When a measured `reliableLiteralSpanTokens` value is supplied through
/// [`Self::with_reliable_literal_span`], the planner first fits the DENSE
/// block inside that measured span in the order BS §53.4 states: protected
/// items are projected into the DENSE block (never the SPARSE block), then
/// the step is narrowed by reducing or omitting only reducible active DENSE
/// items. The span bounds the DENSE block, never the whole package, and is
/// never a usage budget. Only after the DENSE block fits does the planner
/// apply the provider's declared physical context capacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextCapacityPlanner {
    capacity: DeclaredContextCapacity,
    reliable_literal_span_units: Option<u64>,
}

impl ContextCapacityPlanner {
    /// A planner for one declared capacity with no measured attention span.
    pub const fn new(capacity: DeclaredContextCapacity) -> Self {
        Self {
            capacity,
            reliable_literal_span_units: None,
        }
    }

    /// Plan against the provider model's measured `reliableLiteralSpanTokens`.
    #[must_use]
    pub const fn with_reliable_literal_span(mut self, units: Option<u64>) -> Self {
        self.reliable_literal_span_units = units;
        self
    }

    /// The declared capacity.
    pub const fn capacity(self) -> DeclaredContextCapacity {
        self.capacity
    }

    /// The measured reliable literal span, when a profile supplies one.
    pub const fn reliable_literal_span(self) -> Option<u64> {
        self.reliable_literal_span_units
    }

    /// Fit `items` to the measured reliable literal span (DENSE block only)
    /// and the declared capacity.
    ///
    /// Deterministic for a given input slice: the same items always produce
    /// the same plan.
    pub fn plan(&self, items: &[ContextItemRef]) -> CapacityPlan {
        let capacity = self.capacity.units();
        let mut fidelity: Vec<Fidelity> = vec![Fidelity::Exact; items.len()];
        let mut units: Vec<u64> = items
            .iter()
            .map(|item| item.units_at(Fidelity::Exact))
            .collect();
        let mut omitted_flags: Vec<bool> = vec![false; items.len()];
        let mut total: u64 = units.iter().sum();
        let required_units: u64 = items
            .iter()
            .zip(units.iter())
            .filter(|(item, _)| item.role == ContextRole::Required)
            .map(|(_, units)| *units)
            .sum();

        let mut order: Vec<usize> = (0..items.len())
            .filter(|index| items[*index].is_reducible())
            .collect();
        order.sort_by(|left, right| {
            let l = &items[*left];
            let r = &items[*right];
            (l.role.reduction_rank(), l.item_id.as_str())
                .cmp(&(r.role.reduction_rank(), r.item_id.as_str()))
        });

        let mut reductions: Vec<FidelityReduction> = Vec::new();
        let mut omitted: Vec<OmittedItem> = Vec::new();

        // Step 7a (BS §53.4, §53.11): fit the DENSE block inside the measured
        // reliable literal span. Protected items are projected dense and are
        // never reducible; only reducible active dense items may be narrowed.
        if let Some(span) = self.reliable_literal_span_units {
            let dense: Vec<bool> = items.iter().map(is_dense_item).collect();
            let mut dense_units: u64 = units
                .iter()
                .zip(dense.iter())
                .filter(|(_, dense)| **dense)
                .map(|(units, _)| *units)
                .sum();
            let dense_order: Vec<usize> = order
                .iter()
                .copied()
                .filter(|index| dense[*index])
                .collect();
            let mut dense_cursor = 0;
            while dense_units > span {
                while dense_cursor < dense_order.len() && omitted_flags[dense_order[dense_cursor]] {
                    dense_cursor += 1;
                }
                if dense_cursor >= dense_order.len() {
                    break;
                }
                let index = dense_order[dense_cursor];
                let current = fidelity[index];
                if let Some(lower) = current.next_lower() {
                    let units_before = units[index];
                    let units_after = items[index].units_at(lower);
                    fidelity[index] = lower;
                    units[index] = units_after;
                    total = total - units_before + units_after;
                    dense_units = dense_units - units_before + units_after;
                    reductions.push(FidelityReduction {
                        item_id: items[index].item_id.clone(),
                        from: current,
                        to: lower,
                        units_before,
                        units_after,
                    });
                } else {
                    let units_at_omission = units[index];
                    omitted_flags[index] = true;
                    total -= units_at_omission;
                    dense_units -= units_at_omission;
                    omitted.push(OmittedItem {
                        item_id: items[index].item_id.clone(),
                        fidelity: current,
                        units: units_at_omission,
                        reason: OmissionReason::Capacity,
                    });
                    dense_cursor += 1;
                }
            }
        }

        // Step 7b: fit the selected representation to the declared physical
        // capacity only after the DENSE block fits the reliable recall span.
        let mut cursor = 0;
        while total > capacity {
            while cursor < order.len() && omitted_flags[order[cursor]] {
                cursor += 1;
            }
            if cursor >= order.len() {
                break;
            }
            let index = order[cursor];
            let current = fidelity[index];
            if let Some(lower) = current.next_lower() {
                let units_before = units[index];
                let units_after = items[index].units_at(lower);
                fidelity[index] = lower;
                units[index] = units_after;
                total = total - units_before + units_after;
                reductions.push(FidelityReduction {
                    item_id: items[index].item_id.clone(),
                    from: current,
                    to: lower,
                    units_before,
                    units_after,
                });
            } else {
                let units_at_omission = units[index];
                omitted_flags[index] = true;
                total -= units_at_omission;
                omitted.push(OmittedItem {
                    item_id: items[index].item_id.clone(),
                    fidelity: current,
                    units: units_at_omission,
                    reason: OmissionReason::Capacity,
                });
                cursor += 1;
            }
        }

        let planned: Vec<PlannedItem> = items
            .iter()
            .enumerate()
            .filter(|(index, _)| !omitted_flags[*index])
            .map(|(index, item)| PlannedItem {
                item_id: item.item_id.clone(),
                fidelity: fidelity[index],
                units: units[index],
            })
            .collect();

        CapacityPlan {
            items: planned,
            omitted,
            allocation: CapacityAllocation {
                declared_capacity_units: Some(capacity),
                required_units,
                used_units: total,
                exceeded: total > capacity,
                reductions,
            },
        }
    }

    /// A plan with no declared capacity: every item at `EXACT`, nothing
    /// omitted.
    pub fn unconstrained(items: &[ContextItemRef]) -> CapacityPlan {
        let planned: Vec<PlannedItem> = items
            .iter()
            .map(|item| PlannedItem {
                item_id: item.item_id.clone(),
                fidelity: Fidelity::Exact,
                units: item.units_at(Fidelity::Exact),
            })
            .collect();
        let used_units = planned.iter().map(|item| item.units).sum();
        let required_units = items
            .iter()
            .zip(planned.iter())
            .filter(|(item, _)| item.role == ContextRole::Required)
            .map(|(_, planned)| planned.units)
            .sum();
        CapacityPlan {
            items: planned,
            omitted: Vec::new(),
            allocation: CapacityAllocation {
                declared_capacity_units: None,
                required_units,
                used_units,
                exceeded: false,
                reductions: Vec::new(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fidelity::FidelityContent;
    use crate::item::{ContextItemKind, EssentialRole};

    fn item(id: &str, role: ContextRole, body: &str) -> ContextItemRef {
        ContextItemRef::new(id, ContextItemKind::File, FidelityContent::exact(body)).with_role(role)
    }

    #[test]
    fn unconstrained_keeps_everything_exact() {
        let items = vec![item("a", ContextRole::Supporting, "some long content here")];
        let plan = ContextCapacityPlanner::unconstrained(&items);
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].fidelity, Fidelity::Exact);
        assert!(plan.omitted.is_empty());
    }

    #[test]
    fn tiny_capacity_never_drops_required_or_mutation_targets() {
        let body = "pub fn target() { do_work(); }\n";
        let items = vec![
            item("support", ContextRole::Supporting, body),
            item("mutate", ContextRole::Active, body)
                .with_essential_role(EssentialRole::MutationTarget),
            item("required", ContextRole::Required, body),
        ];
        let plan = ContextCapacityPlanner::new(DeclaredContextCapacity::new(1)).plan(&items);
        let kept: Vec<&str> = plan.items.iter().map(|p| p.item_id.as_str()).collect();
        assert!(kept.contains(&"mutate"));
        assert!(kept.contains(&"required"));
        let mutate = plan.items.iter().find(|p| p.item_id == "mutate").unwrap();
        assert_eq!(mutate.fidelity, Fidelity::Exact);
        let required = plan.items.iter().find(|p| p.item_id == "required").unwrap();
        assert_eq!(required.fidelity, Fidelity::Exact);
        assert!(plan.allocation.exceeded);
    }

    #[test]
    fn reduction_order_is_historical_then_supporting_then_active() {
        let body = "pub fn f() { a(); b(); c(); }\n";
        let items = vec![
            item("active", ContextRole::Active, body),
            item("support", ContextRole::Supporting, body),
            item("history", ContextRole::Historical, body),
        ];
        let plan = ContextCapacityPlanner::new(DeclaredContextCapacity::new(1)).plan(&items);
        let reduced: Vec<&str> = plan
            .allocation
            .reductions
            .iter()
            .map(|r| r.item_id.as_str())
            .collect();
        let first_history = reduced.iter().position(|id| *id == "history").unwrap();
        let first_support = reduced.iter().position(|id| *id == "support").unwrap();
        let first_active = reduced.iter().position(|id| *id == "active").unwrap();
        assert!(first_history < first_support);
        assert!(first_support < first_active);
    }

    #[test]
    fn same_input_same_plan() {
        let items = vec![
            item("b", ContextRole::Supporting, "bbb"),
            item("a", ContextRole::Supporting, "aaa"),
        ];
        let planner = ContextCapacityPlanner::new(DeclaredContextCapacity::new(1));
        assert_eq!(planner.plan(&items), planner.plan(&items));
    }

    #[test]
    fn no_capacity_means_no_reduction() {
        let items = vec![item("a", ContextRole::Supporting, "aaa")];
        let plan = ContextCapacityPlanner::new(DeclaredContextCapacity::new(u64::MAX)).plan(&items);
        assert!(plan.allocation.reductions.is_empty());
        assert!(!plan.allocation.exceeded);
    }

    #[test]
    fn provider_selection_prefers_the_smallest_sufficient_capacity() {
        let providers = vec![
            ProviderContextCapacity::new("large", DeclaredContextCapacity::new(100_000)),
            ProviderContextCapacity::new("small", DeclaredContextCapacity::new(1_000)),
            ProviderContextCapacity::new("medium", DeclaredContextCapacity::new(10_000)),
        ];
        let admission = select_provider_capacity(5_000, &providers).unwrap();
        assert_eq!(
            admission,
            CapacityAdmission::Sufficient {
                provider_profile_id: "medium".into(),
                capacity_units: 10_000,
            }
        );
        assert!(admission.is_sufficient());
    }

    #[test]
    fn provider_selection_ties_break_on_profile_id() {
        let providers = vec![
            ProviderContextCapacity::new("b", DeclaredContextCapacity::new(10)),
            ProviderContextCapacity::new("a", DeclaredContextCapacity::new(10)),
        ];
        assert_eq!(
            select_provider_capacity(5, &providers).unwrap(),
            CapacityAdmission::Sufficient {
                provider_profile_id: "a".into(),
                capacity_units: 10,
            }
        );
    }

    fn attention_profile(
        id: &str,
        source: AttentionProfileSource,
        span: Option<usize>,
        declared: usize,
    ) -> AttentionReliabilityProfile {
        AttentionReliabilityProfile {
            profile_id: format!("{id}-profile"),
            provider_profile_id: id.to_string(),
            model_id: format!("{id}-model"),
            source,
            declared_context_tokens: declared,
            reliable_literal_span_tokens: span,
            ..AttentionReliabilityProfile::default()
        }
    }

    #[test]
    fn dense_block_is_fitted_to_the_measured_reliable_span_by_narrowing() {
        let content = FidelityContent::exact("x".repeat(400))
            .with_structural("y".repeat(40))
            .with_semantic("z".repeat(20))
            .with_summary("s".repeat(4));
        let items = vec![ContextItemRef::new("a", ContextItemKind::File, content)];
        let planner = ContextCapacityPlanner::new(DeclaredContextCapacity::new(1_000))
            .with_reliable_literal_span(Some(5));
        let plan = planner.plan(&items);
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].fidelity, Fidelity::Semantic);
        assert_eq!(plan.items[0].units, 5);
        assert!(plan.allocation.reductions.len() >= 2);
        assert!(!plan.allocation.exceeded);
    }

    #[test]
    fn protected_dense_items_are_not_narrowed_for_the_reliable_span() {
        let items = vec![
            item("required", ContextRole::Required, &"x".repeat(400)),
            item("target", ContextRole::Active, &"y".repeat(400))
                .with_essential_role(EssentialRole::MutationTarget),
        ];
        let planner = ContextCapacityPlanner::new(DeclaredContextCapacity::new(1_000))
            .with_reliable_literal_span(Some(5));
        let plan = planner.plan(&items);
        assert_eq!(plan.items.len(), 2);
        for planned in &plan.items {
            assert_eq!(planned.fidelity, Fidelity::Exact);
        }
        assert!(plan.allocation.reductions.is_empty());
    }

    #[test]
    fn provider_selection_satisfies_the_dense_step_from_a_measured_profile() {
        let profiles = vec![
            attention_profile(
                "unprofiled",
                AttentionProfileSource::Unprofiled,
                Some(1_000),
                4_000,
            ),
            attention_profile(
                "declared",
                AttentionProfileSource::Declared,
                Some(2_000),
                4_000,
            ),
            attention_profile("small", AttentionProfileSource::Probed, Some(10), 1_000),
            attention_profile("large", AttentionProfileSource::Probed, Some(100), 1_000),
            attention_profile("learned", AttentionProfileSource::Learned, Some(50), 1_000),
        ];
        let selected = select_provider_for_dense_units(50, &profiles).unwrap();
        assert_eq!(selected.provider_profile_id, "learned");
        assert_eq!(selected.reliable_literal_span_tokens, Some(50));
        assert!(select_provider_for_dense_units(500, &profiles).is_none());
    }

    #[test]
    fn insufficient_capacity_reports_the_shortfall_and_never_fails_work() {
        let providers = vec![
            ProviderContextCapacity::new("a", DeclaredContextCapacity::new(10)),
            ProviderContextCapacity::new("b", DeclaredContextCapacity::new(30)),
        ];
        let admission = select_provider_capacity(50, &providers).unwrap();
        assert_eq!(
            admission,
            CapacityAdmission::Insufficient {
                provider_profile_id: "b".into(),
                capacity_units: 30,
                required_units: 50,
                shortfall_units: 20,
            }
        );
        assert!(!admission.is_sufficient());
        assert_eq!(admission.capacity_units(), 30);
        assert!(select_provider_capacity(1, &[]).is_none());
    }
}
