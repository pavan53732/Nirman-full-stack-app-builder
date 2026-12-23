//! The five network traffic categories of technical architecture §9.3.

/// A network traffic category. A network request must classify into exactly
/// one category; an unclassifiable request is denied by the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NetworkCategory {
    /// Requests to the configured AI provider.
    ProviderTraffic,
    /// Package-manager and dependency-source traffic.
    PackageManagerTraffic,
    /// Network access from the generated Android application.
    AndroidRuntimeTraffic,
    /// Traffic to the Nirman-managed local Android emulator.
    EmulatorTraffic,
    /// Traffic from an external tool.
    ExternalToolTraffic,
}

impl NetworkCategory {
    /// Every category.
    pub const ALL: [Self; 5] = [
        Self::ProviderTraffic,
        Self::PackageManagerTraffic,
        Self::AndroidRuntimeTraffic,
        Self::EmulatorTraffic,
        Self::ExternalToolTraffic,
    ];

    /// The canonical category name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ProviderTraffic => "ProviderTraffic",
            Self::PackageManagerTraffic => "PackageManagerTraffic",
            Self::AndroidRuntimeTraffic => "AndroidRuntimeTraffic",
            Self::EmulatorTraffic => "EmulatorTraffic",
            Self::ExternalToolTraffic => "ExternalToolTraffic",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::NetworkCategory;

    #[test]
    fn exactly_five_unique_categories() {
        assert_eq!(NetworkCategory::ALL.len(), 5);
        for (index, category) in NetworkCategory::ALL.iter().enumerate() {
            assert!(
                !NetworkCategory::ALL[..index].contains(category),
                "duplicate category {category:?}"
            );
        }
    }

    #[test]
    fn category_names_are_stable() {
        let names: Vec<&str> = NetworkCategory::ALL
            .iter()
            .map(|category| category.as_str())
            .collect();
        assert_eq!(
            names,
            vec![
                "ProviderTraffic",
                "PackageManagerTraffic",
                "AndroidRuntimeTraffic",
                "EmulatorTraffic",
                "ExternalToolTraffic",
            ]
        );
    }
}
