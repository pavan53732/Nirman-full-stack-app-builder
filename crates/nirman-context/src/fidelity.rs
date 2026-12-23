//! Fidelity levels and their deterministic content transforms (TA §59.3).
//!
//! The capacity fit of TA §59.6 step 7 may only move an item down the chain
//! `EXACT → STRUCTURAL → SEMANTIC → SUMMARY`. Each level has exactly one
//! deterministic transform, documented on [`FidelityContent::representation`]:
//! the caller-supplied representation for that level when one exists, and a
//! pure fallback derived from the next higher level otherwise. No transform
//! consults a model, a clock, or any mutable state.

/// A context fidelity level of TA §59.3.
///
/// `HISTORICAL` material is represented in the package's `historicalItems`
/// partition at `SUMMARY` fidelity; the four levels here are the transform
/// chain the capacity planner may walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Fidelity {
    /// Verbatim source text, byte-for-byte.
    #[default]
    Exact,
    /// Complete symbol signatures, type declarations, and method headers.
    Structural,
    /// Condensed schema contracts, route tables, and behavioral invariants.
    Semantic,
    /// High-level architectural, module, or package summaries.
    Summary,
}

impl Fidelity {
    /// The canonical uppercase token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "EXACT",
            Self::Structural => "STRUCTURAL",
            Self::Semantic => "SEMANTIC",
            Self::Summary => "SUMMARY",
        }
    }

    /// The next lower fidelity in the capacity-fit chain, if any.
    pub const fn next_lower(self) -> Option<Self> {
        match self {
            Self::Exact => Some(Self::Structural),
            Self::Structural => Some(Self::Semantic),
            Self::Semantic => Some(Self::Summary),
            Self::Summary => None,
        }
    }
}

impl std::fmt::Display for Fidelity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The four-level content of one context item.
///
/// `exact` is mandatory. The other fields are optional pre-computed
/// representations; when absent they are derived deterministically.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FidelityContent {
    /// Verbatim content.
    pub exact: String,
    /// Pre-computed `STRUCTURAL` representation.
    pub structural: Option<String>,
    /// Pre-computed `SEMANTIC` representation.
    pub semantic: Option<String>,
    /// Pre-computed `SUMMARY` representation.
    pub summary: Option<String>,
}

impl FidelityContent {
    /// Content with only an `EXACT` representation.
    pub fn exact(content: impl Into<String>) -> Self {
        Self {
            exact: content.into(),
            ..Self::default()
        }
    }

    /// Attach a pre-computed `STRUCTURAL` representation.
    #[must_use]
    pub fn with_structural(mut self, value: impl Into<String>) -> Self {
        self.structural = Some(value.into());
        self
    }

    /// Attach a pre-computed `SEMANTIC` representation.
    #[must_use]
    pub fn with_semantic(mut self, value: impl Into<String>) -> Self {
        self.semantic = Some(value.into());
        self
    }

    /// Attach a pre-computed `SUMMARY` representation.
    #[must_use]
    pub fn with_summary(mut self, value: impl Into<String>) -> Self {
        self.summary = Some(value.into());
        self
    }

    /// The content at `fidelity`, deterministically.
    ///
    /// * `EXACT` returns [`Self::exact`] unchanged.
    /// * `STRUCTURAL` returns the supplied representation, or the declaration
    ///   lines of `EXACT` in source order.
    /// * `SEMANTIC` returns the supplied representation, or the declaration
    ///   heads of `STRUCTURAL` (text before the first `{`), trimmed and
    ///   de-duplicated in source order.
    /// * `SUMMARY` returns the supplied representation, or the first non-empty
    ///   line of `SEMANTIC`.
    ///
    /// A transform never panics and never depends on anything but `self`.
    pub fn representation(&self, fidelity: Fidelity) -> String {
        match fidelity {
            Fidelity::Exact => self.exact.clone(),
            Fidelity::Structural => self
                .structural
                .clone()
                .unwrap_or_else(|| derive_structural(&self.exact)),
            Fidelity::Semantic => self
                .semantic
                .clone()
                .unwrap_or_else(|| derive_semantic(&self.representation(Fidelity::Structural))),
            Fidelity::Summary => self
                .summary
                .clone()
                .unwrap_or_else(|| derive_summary(&self.representation(Fidelity::Semantic))),
        }
    }
}

/// Approximate context units for `text`: four bytes per unit, rounded up.
///
/// This is a deterministic size estimate used to fit a package to a provider's
/// declared physical context capacity. It is not a tokenizer and it is not a
/// usage budget (ADR-218).
pub fn estimate_units(text: &str) -> u64 {
    (text.len() as u64).div_ceil(4)
}

const DECLARATION_PREFIXES: &[&str] = &[
    "pub ",
    "fn ",
    "struct ",
    "enum ",
    "impl ",
    "trait ",
    "type ",
    "const ",
    "static ",
    "class ",
    "interface ",
    "module ",
    "def ",
    "fun ",
    "object ",
    "val ",
    "var ",
];

fn is_declaration_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.is_empty() {
        return false;
    }
    DECLARATION_PREFIXES
        .iter()
        .any(|prefix| trimmed.starts_with(prefix))
        || trimmed.ends_with('{')
        || (trimmed.ends_with(';') && trimmed.contains('('))
}

fn first_non_empty_line(text: &str) -> Option<String> {
    text.lines()
        .find(|line| !line.trim().is_empty())
        .map(|line| line.trim().to_string())
}

fn derive_structural(exact: &str) -> String {
    let kept: Vec<&str> = exact
        .lines()
        .filter(|line| is_declaration_line(line))
        .collect();
    if kept.is_empty() {
        return first_non_empty_line(exact).unwrap_or_default();
    }
    kept.join("\n")
}

fn derive_semantic(structural: &str) -> String {
    let mut heads: Vec<String> = Vec::new();
    for line in structural.lines() {
        let head = line.split('{').next().unwrap_or(line).trim();
        if head.is_empty() {
            continue;
        }
        if !heads.iter().any(|existing| existing == head) {
            heads.push(head.to_string());
        }
    }
    if heads.is_empty() {
        first_non_empty_line(structural).unwrap_or_default()
    } else {
        heads.join("\n")
    }
}

fn derive_summary(semantic: &str) -> String {
    first_non_empty_line(semantic).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "pub struct Widget {\n    count: u32,\n}\n\npub fn render(w: &Widget) -> String {\n    w.count.to_string()\n}\n";

    #[test]
    fn exact_is_verbatim() {
        let content = FidelityContent::exact(SOURCE);
        assert_eq!(content.representation(Fidelity::Exact), SOURCE);
    }

    #[test]
    fn structural_keeps_declaration_lines_in_order() {
        let content = FidelityContent::exact(SOURCE);
        let structural = content.representation(Fidelity::Structural);
        assert!(structural.contains("pub struct Widget {"));
        assert!(structural.contains("pub fn render"));
        assert!(!structural.contains("count: u32"));
    }

    #[test]
    fn semantic_strips_bodies_and_deduplicates() {
        let content = FidelityContent::exact(SOURCE);
        let semantic = content.representation(Fidelity::Semantic);
        assert!(semantic.contains("pub struct Widget"));
        assert!(!semantic.contains('{'));
    }

    #[test]
    fn summary_is_the_first_semantic_line() {
        let content = FidelityContent::exact(SOURCE);
        assert_eq!(
            content.representation(Fidelity::Summary),
            "pub struct Widget"
        );
    }

    #[test]
    fn supplied_representations_win() {
        let content = FidelityContent::exact(SOURCE)
            .with_structural("S")
            .with_semantic("M")
            .with_summary("Y");
        assert_eq!(content.representation(Fidelity::Structural), "S");
        assert_eq!(content.representation(Fidelity::Semantic), "M");
        assert_eq!(content.representation(Fidelity::Summary), "Y");
    }

    #[test]
    fn transforms_are_deterministic() {
        let content = FidelityContent::exact(SOURCE);
        for fidelity in [
            Fidelity::Exact,
            Fidelity::Structural,
            Fidelity::Semantic,
            Fidelity::Summary,
        ] {
            assert_eq!(
                content.representation(fidelity),
                content.representation(fidelity)
            );
        }
    }

    #[test]
    fn next_lower_walks_the_capacity_chain() {
        assert_eq!(Fidelity::Exact.next_lower(), Some(Fidelity::Structural));
        assert_eq!(Fidelity::Structural.next_lower(), Some(Fidelity::Semantic));
        assert_eq!(Fidelity::Semantic.next_lower(), Some(Fidelity::Summary));
        assert_eq!(Fidelity::Summary.next_lower(), None);
    }

    #[test]
    fn unit_estimate_rounds_up() {
        assert_eq!(estimate_units(""), 0);
        assert_eq!(estimate_units("a"), 1);
        assert_eq!(estimate_units("abcd"), 1);
        assert_eq!(estimate_units("abcde"), 2);
    }
}
