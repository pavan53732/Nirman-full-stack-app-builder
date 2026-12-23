//! Affected-test selection, cached-result reuse, and regression sharding
//! inputs for the validation coordinator (TA §23.5; M20).
//!
//! TA §23.5: "The validation coordinator must compute affected tests from the
//! changed-file set, symbol/dependency graph, route ownership, fixtures,
//! configuration changes, and recent failure fingerprints. It should run the
//! smallest affected test set first, reuse valid cached results, shard
//! independent regression suites, and periodically run the complete
//! regression suite. A test result is reusable only when the source revision,
//! environment fingerprint, dependency lock, test configuration, and relevant
//! inputs match."
//!
//! These records are implementation-detail inputs to that computation, not
//! canonical schemas: TA §23.5 fixes the six inputs and the reuse identity but
//! does not name a schema for them.

use std::collections::{BTreeMap, BTreeSet};

/// The six inputs TA §23.5 requires before affected tests are computed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AffectedTestSelectionInputs {
    /// The changed-file set.
    pub changed_files: BTreeSet<String>,
    /// The changed symbols of the symbol/dependency graph.
    pub changed_symbols: BTreeSet<String>,
    /// The changed routes, by route ownership.
    pub changed_routes: BTreeSet<String>,
    /// The changed fixtures.
    pub changed_fixtures: BTreeSet<String>,
    /// The changed configuration keys.
    pub changed_configuration: BTreeSet<String>,
    /// The recent failure fingerprints.
    pub recent_failure_fingerprints: BTreeSet<String>,
}

impl AffectedTestSelectionInputs {
    /// Whether one test is affected by these inputs.
    ///
    /// A test is affected when any of its declared inputs intersects a changed
    /// input, or when it carries a recent failure fingerprint.
    pub fn is_affected(&self, test: &TestCaseInputs) -> bool {
        intersects(&self.changed_files, &test.source_files)
            || intersects(&self.changed_symbols, &test.symbols)
            || intersects(&self.changed_routes, &test.routes)
            || intersects(&self.changed_fixtures, &test.fixtures)
            || intersects(&self.changed_configuration, &test.configuration)
            || test
                .failure_fingerprint
                .as_ref()
                .is_some_and(|fingerprint| self.recent_failure_fingerprints.contains(fingerprint))
    }

    /// The smallest affected test set, ordered by test id.
    ///
    /// TA §23.5: "run the smallest affected test set first". A test that none
    /// of the six inputs touch is not selected, so it is not run ahead of the
    /// regression suite.
    pub fn select<'a>(&self, tests: &'a [TestCaseInputs]) -> Vec<&'a TestCaseInputs> {
        let mut affected: Vec<&TestCaseInputs> =
            tests.iter().filter(|test| self.is_affected(test)).collect();
        affected.sort_by(|left, right| left.test_id.cmp(&right.test_id));
        affected
    }
}

fn intersects(changed: &BTreeSet<String>, declared: &BTreeSet<String>) -> bool {
    !changed.is_disjoint(declared)
}

/// The inputs one test declares to the selection and sharding computation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestCaseInputs {
    /// Stable test identity.
    pub test_id: String,
    /// Source files the test reads.
    pub source_files: BTreeSet<String>,
    /// Symbols the test exercises.
    pub symbols: BTreeSet<String>,
    /// Routes the test owns.
    pub routes: BTreeSet<String>,
    /// Fixtures the test uses.
    pub fixtures: BTreeSet<String>,
    /// Configuration keys the test reads.
    pub configuration: BTreeSet<String>,
    /// The failure fingerprint of the test's last failure, when it failed.
    pub failure_fingerprint: Option<String>,
}

impl TestCaseInputs {
    /// Create a test input record with only its identity.
    pub fn new(test_id: impl Into<String>) -> Self {
        Self {
            test_id: test_id.into(),
            ..Self::default()
        }
    }
}

/// The identity a cached test result must match to be reused (TA §23.5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestResultReuseKey {
    /// The source revision the result was produced at.
    pub source_revision: String,
    /// The environment fingerprint.
    pub environment_fingerprint: String,
    /// The dependency lock identity.
    pub dependency_lock: String,
    /// The test configuration identity.
    pub test_configuration: String,
    /// The hash of the relevant inputs.
    pub relevant_inputs_hash: String,
}

/// One cached test result and the identity it was produced under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedTestResult {
    /// The test the result belongs to.
    pub test_id: String,
    /// The identity the result was produced under.
    pub key: TestResultReuseKey,
    /// Whether the cached run passed.
    pub passed: bool,
}

impl CachedTestResult {
    /// Whether this result may be reused for `key`.
    ///
    /// TA §23.5: "A test result is reusable only when the source revision,
    /// environment fingerprint, dependency lock, test configuration, and
    /// relevant inputs match." Every component must match; a partial match
    /// re-runs the test.
    pub fn is_reusable_for(&self, key: &TestResultReuseKey) -> bool {
        self.key == *key
    }
}

/// One deterministic shard of a regression suite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegressionShard {
    /// The shard index, from zero.
    pub index: usize,
    /// The test ids assigned to this shard, sorted.
    pub test_ids: Vec<String>,
}

/// Inputs for sharding an independent regression suite (TA §23.5).
///
/// Two tests are treated as dependent when they share a fixture, a
/// configuration key, or a route, because those are the mutable resources
/// that make parallel execution interfere. Tests that share none are
/// independent and may run in different shards.
#[derive(Debug, Clone, Copy)]
pub struct RegressionShardingInputs<'a> {
    /// The tests of the regression suite.
    pub tests: &'a [TestCaseInputs],
    /// The requested shard count; a value of zero is treated as one.
    pub shard_count: usize,
}

impl RegressionShardingInputs<'_> {
    /// Partition the suite into deterministic, balanced shards.
    ///
    /// Dependency groups are kept whole, so no shard runs two tests that
    /// share a fixture, configuration key, or route. Groups are placed largest
    /// first onto the least-loaded shard, with ties broken by shard index, so
    /// the same inputs always produce the same shards. Shards with no tests
    /// are omitted.
    pub fn shard(&self) -> Vec<RegressionShard> {
        if self.tests.is_empty() {
            return Vec::new();
        }
        let shard_count = self.shard_count.max(1);
        let mut groups = dependency_groups(self.tests);
        groups.sort_by(|left, right| {
            right
                .len()
                .cmp(&left.len())
                .then_with(|| left[0].cmp(&right[0]))
        });

        let mut assigned: Vec<Vec<String>> = vec![Vec::new(); shard_count];
        let mut sizes = vec![0usize; shard_count];
        for group in groups {
            let (target, _) = sizes
                .iter()
                .enumerate()
                .min_by_key(|(index, size)| (*size, *index))
                .unwrap_or((0, &0));
            sizes[target] += group.len();
            assigned[target].extend(
                group
                    .into_iter()
                    .map(|index| self.tests[index].test_id.clone()),
            );
        }

        assigned
            .into_iter()
            .enumerate()
            .filter(|(_, test_ids)| !test_ids.is_empty())
            .map(|(index, mut test_ids)| {
                test_ids.sort();
                RegressionShard { index, test_ids }
            })
            .collect()
    }
}

/// Connected components of tests that share a mutable test resource.
fn dependency_groups(tests: &[TestCaseInputs]) -> Vec<Vec<usize>> {
    let mut parent: Vec<usize> = (0..tests.len()).collect();
    let mut owners: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for (index, test) in tests.iter().enumerate() {
        let resources = [
            ("fixture", &test.fixtures),
            ("configuration", &test.configuration),
            ("route", &test.routes),
        ];
        for (kind, values) in resources {
            for value in values {
                match owners.get(&(kind, value.as_str())) {
                    Some(&owner) => union(&mut parent, index, owner),
                    None => {
                        owners.insert((kind, value.as_str()), index);
                    }
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for index in 0..tests.len() {
        let root = find(&mut parent, index);
        groups.entry(root).or_default().push(index);
    }
    let mut groups: Vec<Vec<usize>> = groups.into_values().collect();
    for group in &mut groups {
        group.sort_by(|left, right| tests[*left].test_id.cmp(&tests[*right].test_id));
    }
    groups
}

fn find(parent: &mut [usize], mut index: usize) -> usize {
    while parent[index] != index {
        parent[index] = parent[parent[index]];
        index = parent[index];
    }
    index
}

fn union(parent: &mut [usize], left: usize, right: usize) {
    let left = find(parent, left);
    let right = find(parent, right);
    if left != right {
        parent[left] = right;
    }
}
