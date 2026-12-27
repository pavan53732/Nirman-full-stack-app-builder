//! Durable skill ledger: the persisted registry index, versioned package
//! records, admissions, and invocations (M119, TA §19.1).
//!
//! The ledger is a deterministic JSON document: every map is a `BTreeMap`, so
//! serialization order depends only on the sorted keys and never on
//! filesystem enumeration order or insertion history. Saving is atomic (write
//! a sibling temporary file, then rename), and the index can be rebuilt from
//! the skills root on every start while the ledger state it carries survives
//! the rescan.
//!
//! # Versioning
//!
//! `packages` is keyed by skill id and then by version, so distinct versions
//! coexist. Re-saving the same `(skillId, version)` upserts and keeps the
//! original `installedAt`/`lastUsedAt`. `activeVersions` names the version
//! selection reads; a rescan never changes an existing active version, so an
//! explicit rollback survives the next rescan. `activate` moves forward or to
//! any other installed version and `rollback` requires an older one.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use nirman_domain::environment::fnv1a_hex;
use serde::{Deserialize, Serialize};

use crate::admission::SkillAdmission;
use crate::invocation::SkillInvocationRecord;
use crate::manifest::SkillManifest;
use crate::package::SkillPackage;
use crate::registry::SkillsRegistry;

/// Ledger document version. A file written by a different version is refused
/// rather than reinterpreted.
pub const LEDGER_SCHEMA_VERSION: u32 = 1;

/// The versions of one skill, keyed by the version string.
pub type SkillVersions = BTreeMap<String, SkillPackage>;

/// One discovered package in the persisted index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillIndexEntry {
    /// Skill identity.
    pub skill_id: String,
    /// Version the discovered manifest declares.
    pub version: String,
    /// First path segment below the skills root.
    pub category: String,
    /// Manifest path relative to the skills root, `/`-separated.
    pub manifest_path: String,
    /// Instruction body path declared by the manifest.
    pub source_path: String,
    /// Deterministic fingerprint of the manifest's static fields.
    pub manifest_fingerprint: String,
}

/// What one rescan changed. Every list is in ascending skill-id order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RescanReport {
    /// Skill ids indexed for the first time.
    pub added: Vec<String>,
    /// Skill ids whose manifest fingerprint or version changed.
    pub updated: Vec<String>,
    /// Skill ids whose index entry is unchanged.
    pub unchanged: Vec<String>,
    /// Skill ids no longer present below the root. Their version history is
    /// retained in `packages`.
    pub removed: Vec<String>,
}

impl RescanReport {
    /// Whether the rescan changed nothing.
    #[must_use]
    pub fn is_unchanged(&self) -> bool {
        self.added.is_empty() && self.updated.is_empty() && self.removed.is_empty()
    }
}

/// Result of saving a package version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallOutcome {
    /// The `(skillId, version)` pair was new.
    Added,
    /// The pair existed and was upserted.
    Updated,
}

/// A ledger persistence, version, or record failure.
#[derive(Debug)]
pub enum SkillLedgerError {
    /// A filesystem read, write, or rename failed.
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// The ledger document is not valid JSON of the ledger shape.
    Malformed {
        /// Ledger path.
        path: PathBuf,
        /// Underlying JSON error.
        source: serde_json::Error,
    },
    /// The document was written by an unsupported schema version.
    UnsupportedSchemaVersion {
        /// Ledger path.
        path: PathBuf,
        /// Version found in the document.
        found: u32,
        /// Version this build supports.
        supported: u32,
    },
    /// No package exists for the skill id.
    UnknownSkill {
        /// Requested skill id.
        skill_id: String,
    },
    /// No package exists for the skill id and version.
    UnknownVersion {
        /// Requested skill id.
        skill_id: String,
        /// Requested version.
        version: String,
    },
    /// The version exists but is disabled.
    VersionDisabled {
        /// Skill id.
        skill_id: String,
        /// Disabled version.
        version: String,
    },
    /// The skill has no active version.
    NoActiveVersion {
        /// Skill id.
        skill_id: String,
    },
    /// A rollback was requested to a version that is not older than the
    /// active one.
    NotAnOlderVersion {
        /// Skill id.
        skill_id: String,
        /// Currently active version.
        active: String,
        /// Requested version.
        requested: String,
    },
    /// An admission with this id is already recorded.
    DuplicateAdmission {
        /// The contested id.
        admission_id: String,
    },
    /// An invocation with this id is already recorded.
    DuplicateInvocation {
        /// The contested id.
        invocation_id: String,
    },
    /// No invocation exists for the id.
    UnknownInvocation {
        /// Requested id.
        invocation_id: String,
    },
}

impl fmt::Display for SkillLedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => {
                write!(f, "skill ledger I/O failed at {}: {source}", path.display())
            }
            Self::Malformed { path, source } => {
                write!(f, "malformed skill ledger {}: {source}", path.display())
            }
            Self::UnsupportedSchemaVersion {
                path,
                found,
                supported,
            } => write!(
                f,
                "skill ledger {} has schema version {found}; this build supports {supported}",
                path.display()
            ),
            Self::UnknownSkill { skill_id } => write!(f, "no skill package for `{skill_id}`"),
            Self::UnknownVersion { skill_id, version } => {
                write!(f, "skill `{skill_id}` has no version `{version}`")
            }
            Self::VersionDisabled { skill_id, version } => {
                write!(f, "skill `{skill_id}` version `{version}` is disabled")
            }
            Self::NoActiveVersion { skill_id } => {
                write!(f, "skill `{skill_id}` has no active version")
            }
            Self::NotAnOlderVersion {
                skill_id,
                active,
                requested,
            } => write!(
                f,
                "rollback of `{skill_id}` to `{requested}` refused: active version `{active}` is not newer"
            ),
            Self::DuplicateAdmission { admission_id } => {
                write!(f, "admission `{admission_id}` is already recorded")
            }
            Self::DuplicateInvocation { invocation_id } => {
                write!(f, "invocation `{invocation_id}` is already recorded")
            }
            Self::UnknownInvocation { invocation_id } => {
                write!(f, "no invocation `{invocation_id}` is recorded")
            }
        }
    }
}

impl std::error::Error for SkillLedgerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Malformed { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// The durable skill ledger.
///
/// One document holds the registry index, every package version, the active
/// version per skill, and every admission and invocation record. All maps are
/// ordered, so an unchanged ledger serializes to identical bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillLedger {
    schema_version: u32,
    next_admission_sequence: u64,
    next_invocation_sequence: u64,
    index: BTreeMap<String, SkillIndexEntry>,
    packages: BTreeMap<String, SkillVersions>,
    active_versions: BTreeMap<String, String>,
    admissions: BTreeMap<String, SkillAdmission>,
    invocations: BTreeMap<String, SkillInvocationRecord>,
}

impl Default for SkillLedger {
    fn default() -> Self {
        Self::new()
    }
}

impl SkillLedger {
    /// An empty ledger.
    #[must_use]
    pub fn new() -> Self {
        Self {
            schema_version: LEDGER_SCHEMA_VERSION,
            next_admission_sequence: 0,
            next_invocation_sequence: 0,
            index: BTreeMap::new(),
            packages: BTreeMap::new(),
            active_versions: BTreeMap::new(),
            admissions: BTreeMap::new(),
            invocations: BTreeMap::new(),
        }
    }

    /// Reads a ledger document from disk.
    ///
    /// # Errors
    ///
    /// Returns [`SkillLedgerError::Io`] when the file cannot be read,
    /// [`SkillLedgerError::Malformed`] when it is not a ledger, and
    /// [`SkillLedgerError::UnsupportedSchemaVersion`] when it was written by a
    /// different schema version.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, SkillLedgerError> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|source| SkillLedgerError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let ledger: Self =
            serde_json::from_slice(&bytes).map_err(|source| SkillLedgerError::Malformed {
                path: path.to_path_buf(),
                source,
            })?;
        if ledger.schema_version != LEDGER_SCHEMA_VERSION {
            return Err(SkillLedgerError::UnsupportedSchemaVersion {
                path: path.to_path_buf(),
                found: ledger.schema_version,
                supported: LEDGER_SCHEMA_VERSION,
            });
        }
        Ok(ledger)
    }

    /// Writes the ledger atomically: a sibling temporary file is written,
    /// then renamed over the destination, so a crash cannot leave a truncated
    /// ledger.
    ///
    /// # Errors
    ///
    /// Returns [`SkillLedgerError::Io`] when the directory cannot be created,
    /// the temporary file cannot be written, or the rename fails.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), SkillLedgerError> {
        let path = path.as_ref();
        let bytes =
            serde_json::to_vec_pretty(self).map_err(|source| SkillLedgerError::Malformed {
                path: path.to_path_buf(),
                source,
            })?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|source| SkillLedgerError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let mut temporary = path.as_os_str().to_owned();
        temporary.push(".tmp");
        let temporary = PathBuf::from(temporary);
        std::fs::write(&temporary, &bytes).map_err(|source| SkillLedgerError::Io {
            path: temporary.clone(),
            source,
        })?;
        std::fs::rename(&temporary, path).map_err(|source| {
            let _ = std::fs::remove_file(&temporary);
            SkillLedgerError::Io {
                path: path.to_path_buf(),
                source,
            }
        })
    }

    /// Rebuilds the registry index from `registry`, preserving ledger state.
    ///
    /// A package whose manifest fingerprint and version are unchanged keeps
    /// its `SkillPackage` record untouched. A changed or new package gets an
    /// index entry, and a `SkillPackage` record is created for its version if
    /// that version is not yet known. An existing active version is never
    /// changed by a rescan, so a rollback survives it. Removed packages leave
    /// the index but keep their version history.
    pub fn rescan(&mut self, registry: &SkillsRegistry, at: impl Into<String>) -> RescanReport {
        let at = at.into();
        let mut report = RescanReport::default();
        let mut present = BTreeSet::new();

        for skill in registry.skills() {
            let skill_id = skill.skill_id().to_owned();
            present.insert(skill_id.clone());
            let manifest = skill.manifest();
            let version = manifest.version.clone();
            let fingerprint = manifest_fingerprint(manifest);
            let entry = SkillIndexEntry {
                skill_id: skill_id.clone(),
                version: version.clone(),
                category: skill.category().to_owned(),
                manifest_path: relative_path(registry.root(), skill.manifest_path()),
                source_path: manifest.source_path.clone(),
                manifest_fingerprint: fingerprint.clone(),
            };

            let change = match self.index.get(&skill_id) {
                Some(previous)
                    if previous.manifest_fingerprint == fingerprint
                        && previous.version == version =>
                {
                    IndexChange::Unchanged
                }
                Some(_) => IndexChange::Updated,
                None => IndexChange::Added,
            };
            match change {
                IndexChange::Unchanged => report.unchanged.push(skill_id.clone()),
                IndexChange::Updated => {
                    report.updated.push(skill_id.clone());
                    self.index.insert(skill_id.clone(), entry);
                }
                IndexChange::Added => {
                    report.added.push(skill_id.clone());
                    self.index.insert(skill_id.clone(), entry);
                }
            }

            self.packages
                .entry(skill_id.clone())
                .or_default()
                .entry(version.clone())
                .or_insert_with(|| SkillPackage::from_registered(skill, at.clone()));
            self.active_versions.entry(skill_id).or_insert(version);
        }

        let removed = self
            .index
            .keys()
            .filter(|skill_id| !present.contains(*skill_id))
            .cloned()
            .collect::<Vec<_>>();
        for skill_id in &removed {
            self.index.remove(skill_id);
        }
        report.removed = removed;
        report
    }

    /// The persisted index, in ascending skill-id order.
    #[must_use]
    pub fn index(&self) -> &BTreeMap<String, SkillIndexEntry> {
        &self.index
    }

    /// The index entry for one skill.
    #[must_use]
    pub fn index_entry(&self, skill_id: &str) -> Option<&SkillIndexEntry> {
        self.index.get(skill_id)
    }

    /// A deterministic fingerprint of the index content, independent of the
    /// order entries were discovered in.
    #[must_use]
    pub fn index_fingerprint(&self) -> String {
        let parts = self
            .index
            .iter()
            .map(|(skill_id, entry)| {
                format!(
                    "{skill_id}|{}|{}|{}|{}",
                    entry.version, entry.category, entry.manifest_path, entry.manifest_fingerprint
                )
            })
            .collect::<Vec<_>>();
        let refs = parts.iter().map(String::as_str).collect::<Vec<_>>();
        fnv1a_hex(&refs)
    }

    /// One package version.
    #[must_use]
    pub fn package(&self, skill_id: &str, version: &str) -> Option<&SkillPackage> {
        self.packages
            .get(skill_id)
            .and_then(|versions| versions.get(version))
    }

    /// All installed version strings of a skill, ordered by
    /// [`compare_versions`] (ascending).
    #[must_use]
    pub fn versions(&self, skill_id: &str) -> Vec<&str> {
        let Some(versions) = self.packages.get(skill_id) else {
            return Vec::new();
        };
        let mut names = versions.keys().map(String::as_str).collect::<Vec<_>>();
        names.sort_by(|left, right| compare_versions(left, right));
        names
    }

    /// The version selection currently reads.
    #[must_use]
    pub fn active_version(&self, skill_id: &str) -> Option<&str> {
        self.active_versions.get(skill_id).map(String::as_str)
    }

    /// The active package of a skill.
    #[must_use]
    pub fn active_package(&self, skill_id: &str) -> Option<&SkillPackage> {
        self.active_version(skill_id)
            .and_then(|version| self.package(skill_id, version))
    }

    /// Saves one package version, upserting an existing one.
    ///
    /// An upsert keeps the record's original `installedAt` and `lastUsedAt`:
    /// they are ledger facts, not manifest fields. The first version of a skill
    /// becomes active.
    pub fn install(&mut self, mut package: SkillPackage) -> InstallOutcome {
        let skill_id = package.skill_id.clone();
        let version = package.version.clone();
        let versions = self.packages.entry(skill_id.clone()).or_default();
        let outcome = match versions.get(&version) {
            Some(existing) => {
                package.installed_at.clone_from(&existing.installed_at);
                if package.last_used_at.is_none() {
                    package.last_used_at.clone_from(&existing.last_used_at);
                }
                InstallOutcome::Updated
            }
            None => InstallOutcome::Added,
        };
        versions.insert(version.clone(), package);
        self.active_versions.entry(skill_id).or_insert(version);
        outcome
    }

    /// Makes an installed, enabled version active.
    ///
    /// # Errors
    ///
    /// Returns [`SkillLedgerError::UnknownVersion`] or
    /// [`SkillLedgerError::VersionDisabled`] when the version cannot be used.
    pub fn activate(&mut self, skill_id: &str, version: &str) -> Result<(), SkillLedgerError> {
        let package =
            self.package(skill_id, version)
                .ok_or_else(|| SkillLedgerError::UnknownVersion {
                    skill_id: skill_id.to_owned(),
                    version: version.to_owned(),
                })?;
        if !package.enabled {
            return Err(SkillLedgerError::VersionDisabled {
                skill_id: skill_id.to_owned(),
                version: version.to_owned(),
            });
        }
        self.active_versions
            .insert(skill_id.to_owned(), version.to_owned());
        Ok(())
    }

    /// Reverts to an older installed version of a skill.
    ///
    /// # Errors
    ///
    /// Returns [`SkillLedgerError::UnknownSkill`],
    /// [`SkillLedgerError::UnknownVersion`],
    /// [`SkillLedgerError::VersionDisabled`], [`SkillLedgerError::NoActiveVersion`],
    /// or [`SkillLedgerError::NotAnOlderVersion`].
    pub fn rollback(&mut self, skill_id: &str, version: &str) -> Result<(), SkillLedgerError> {
        let active = self
            .active_version(skill_id)
            .ok_or_else(|| SkillLedgerError::NoActiveVersion {
                skill_id: skill_id.to_owned(),
            })?
            .to_owned();
        let target =
            self.package(skill_id, version)
                .ok_or_else(|| SkillLedgerError::UnknownVersion {
                    skill_id: skill_id.to_owned(),
                    version: version.to_owned(),
                })?;
        if !target.enabled {
            return Err(SkillLedgerError::VersionDisabled {
                skill_id: skill_id.to_owned(),
                version: version.to_owned(),
            });
        }
        if compare_versions(version, &active) != Ordering::Less {
            return Err(SkillLedgerError::NotAnOlderVersion {
                skill_id: skill_id.to_owned(),
                active,
                requested: version.to_owned(),
            });
        }
        self.active_versions
            .insert(skill_id.to_owned(), version.to_owned());
        Ok(())
    }

    /// Disables one version. A disabled active version makes selection
    /// `NOT_INVOCABLE`.
    ///
    /// # Errors
    ///
    /// Returns [`SkillLedgerError::UnknownVersion`] when it is not installed.
    pub fn disable(&mut self, skill_id: &str, version: &str) -> Result<(), SkillLedgerError> {
        let package = self
            .packages
            .get_mut(skill_id)
            .and_then(|versions| versions.get_mut(version))
            .ok_or_else(|| SkillLedgerError::UnknownVersion {
                skill_id: skill_id.to_owned(),
                version: version.to_owned(),
            })?;
        package.disable();
        Ok(())
    }

    /// Re-enables one version.
    ///
    /// # Errors
    ///
    /// Returns [`SkillLedgerError::UnknownVersion`] when it is not installed.
    pub fn enable(&mut self, skill_id: &str, version: &str) -> Result<(), SkillLedgerError> {
        let package = self
            .packages
            .get_mut(skill_id)
            .and_then(|versions| versions.get_mut(version))
            .ok_or_else(|| SkillLedgerError::UnknownVersion {
                skill_id: skill_id.to_owned(),
                version: version.to_owned(),
            })?;
        package.enable();
        Ok(())
    }

    /// Records a use of one version.
    ///
    /// # Errors
    ///
    /// Returns [`SkillLedgerError::UnknownVersion`] when it is not installed.
    pub fn mark_used(
        &mut self,
        skill_id: &str,
        version: &str,
        at: impl Into<String>,
    ) -> Result<(), SkillLedgerError> {
        let package = self
            .packages
            .get_mut(skill_id)
            .and_then(|versions| versions.get_mut(version))
            .ok_or_else(|| SkillLedgerError::UnknownVersion {
                skill_id: skill_id.to_owned(),
                version: version.to_owned(),
            })?;
        package.mark_used(at);
        Ok(())
    }

    /// Allocates the next admission identity. The sequence is part of the
    /// ledger, so ids never repeat across restarts.
    pub fn next_admission_id(&mut self) -> String {
        self.next_admission_sequence += 1;
        format!("admission-{:06}", self.next_admission_sequence)
    }

    /// Allocates the next invocation identity.
    pub fn next_invocation_id(&mut self) -> String {
        self.next_invocation_sequence += 1;
        format!("invocation-{:06}", self.next_invocation_sequence)
    }

    /// Records one admission.
    ///
    /// # Errors
    ///
    /// Returns [`SkillLedgerError::DuplicateAdmission`] when the id is taken.
    pub fn record_admission(&mut self, admission: SkillAdmission) -> Result<(), SkillLedgerError> {
        if self.admissions.contains_key(&admission.admission_id) {
            return Err(SkillLedgerError::DuplicateAdmission {
                admission_id: admission.admission_id,
            });
        }
        self.admissions
            .insert(admission.admission_id.clone(), admission);
        Ok(())
    }

    /// All recorded admissions, in ascending id order.
    #[must_use]
    pub fn admissions(&self) -> &BTreeMap<String, SkillAdmission> {
        &self.admissions
    }

    /// Records one invocation.
    ///
    /// # Errors
    ///
    /// Returns [`SkillLedgerError::DuplicateInvocation`] when the id is taken.
    pub fn record_invocation(
        &mut self,
        invocation: SkillInvocationRecord,
    ) -> Result<(), SkillLedgerError> {
        if self.invocations.contains_key(&invocation.invocation_id) {
            return Err(SkillLedgerError::DuplicateInvocation {
                invocation_id: invocation.invocation_id,
            });
        }
        self.invocations
            .insert(invocation.invocation_id.clone(), invocation);
        Ok(())
    }

    /// Replaces an existing invocation after it was advanced.
    ///
    /// # Errors
    ///
    /// Returns [`SkillLedgerError::UnknownInvocation`] when it was never
    /// recorded.
    pub fn replace_invocation(
        &mut self,
        invocation: SkillInvocationRecord,
    ) -> Result<(), SkillLedgerError> {
        if !self.invocations.contains_key(&invocation.invocation_id) {
            return Err(SkillLedgerError::UnknownInvocation {
                invocation_id: invocation.invocation_id,
            });
        }
        self.invocations
            .insert(invocation.invocation_id.clone(), invocation);
        Ok(())
    }

    /// One recorded invocation.
    #[must_use]
    pub fn invocation(&self, invocation_id: &str) -> Option<&SkillInvocationRecord> {
        self.invocations.get(invocation_id)
    }

    /// All recorded invocations, in ascending id order.
    #[must_use]
    pub fn invocations(&self) -> &BTreeMap<String, SkillInvocationRecord> {
        &self.invocations
    }

    /// Mirrors an authoritative invalidation into this derived projection,
    /// marking every pending invocation of `task_id` as invalidated by
    /// `cause` and returning how many were marked.
    ///
    /// This is not an authority. The durable authority is the SQLite
    /// `skill_invocation_records` table, whose pending rows are invalidated by
    /// `Ledger::invalidate_skill_invocations` (TA §19.1, §57.5); production
    /// code calls this only after that commit succeeds.
    pub fn project_invalidation(&mut self, task_id: &str, cause: &str) -> usize {
        let mut invalidated = 0;
        for invocation in self.invocations.values_mut() {
            if invocation.task_id != task_id
                || invocation.invalidated_by.is_some()
                || invocation.outcome.is_some()
            {
                continue;
            }
            invocation.invalidated_by = Some(cause.to_owned());
            invalidated += 1;
        }
        invalidated
    }

    /// Marks every live invocation bound to a changed environment
    /// fingerprint, skill version, or project revision as invalidated,
    /// returning the affected invocation ids (TA §19.1: an invocation is
    /// invalidated when the environment fingerprint, skill version, or project
    /// revision it was bound to changes).
    ///
    /// This is a derived-projection helper for the pure crate tests; the
    /// durable authority is the SQLite ledger, and production invalidation
    /// reaches this projection through [`Self::project_invalidation`].
    ///
    /// Passing `None` for an axis leaves it unchecked. `skill_versions` maps a
    /// skill id to the version the ledger currently resolves for it; a live
    /// invocation whose pinned `skillVersion` (ADR-154) differs from its
    /// skill's entry is invalidated. This sets `invalidatedBy`; downstream
    /// evidence invalidation is the evidence authority's dependency-graph work
    /// (TA §23).
    pub fn invalidate_dependent_invocations(
        &mut self,
        environment_fingerprint: Option<&str>,
        project_revision: Option<&str>,
        skill_versions: Option<&BTreeMap<String, String>>,
        reason: &str,
    ) -> Vec<String> {
        let mut invalidated = Vec::new();
        for invocation in self.invocations.values_mut() {
            if invocation.invalidated_by.is_some() {
                continue;
            }
            let fingerprint_changed = environment_fingerprint
                .is_some_and(|current| current != invocation.environment_fingerprint);
            let revision_changed =
                project_revision.is_some_and(|current| current != invocation.project_revision);
            let version_changed = skill_versions
                .and_then(|versions| versions.get(&invocation.skill_id))
                .is_some_and(|current| *current != invocation.skill_version);
            if fingerprint_changed || revision_changed || version_changed {
                invocation.invalidated_by = Some(reason.to_owned());
                invalidated.push(invocation.invocation_id.clone());
            }
        }
        invalidated
    }
}

/// What a rescan observed for one already-known skill.
enum IndexChange {
    Added,
    Updated,
    Unchanged,
}

/// Deterministic total order over version strings.
///
/// Segments are split on `.`. A segment compares its leading digit run
/// numerically, then its remaining text: an empty remainder (a release) sorts
/// after a non-empty one (a pre-release). A shorter version that is a prefix of
/// a longer one sorts first. This is deterministic, not full SemVer precedence.
#[must_use]
pub fn compare_versions(left: &str, right: &str) -> Ordering {
    let mut left_segments = left.split('.');
    let mut right_segments = right.split('.');
    loop {
        match (left_segments.next(), right_segments.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(left_segment), Some(right_segment)) => {
                let order = compare_segment(left_segment, right_segment);
                if order != Ordering::Equal {
                    return order;
                }
            }
        }
    }
}

/// Compares one version segment.
fn compare_segment(left: &str, right: &str) -> Ordering {
    let (left_number, left_rest) = split_numeric_prefix(left);
    let (right_number, right_rest) = split_numeric_prefix(right);
    match (left_number, right_number) {
        (Some(left_number), Some(right_number)) => {
            match left_number.cmp(&right_number) {
                Ordering::Equal => {}
                other => return other,
            }
            // A release (no suffix) is newer than a pre-release suffix.
            match (left_rest.is_empty(), right_rest.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => left_rest.cmp(right_rest),
            }
        }
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        (None, None) => left.cmp(right),
    }
}

/// Splits a leading ASCII digit run from the rest of a segment.
fn split_numeric_prefix(segment: &str) -> (Option<u64>, &str) {
    let digits = segment
        .char_indices()
        .take_while(|(_, character)| character.is_ascii_digit())
        .map(|(index, character)| index + character.len_utf8())
        .last();
    match digits {
        Some(end) => (segment[..end].parse().ok(), &segment[end..]),
        None => (None, segment),
    }
}

/// Deterministic fingerprint of a manifest's static fields.
fn manifest_fingerprint(manifest: &SkillManifest) -> String {
    let mut parts = vec![
        format!("skillId={}", manifest.skill_id),
        format!("name={}", manifest.name),
        format!("description={}", manifest.description),
        format!("version={}", manifest.version),
        format!("scope={}", manifest.scope.as_str()),
        format!("sourcePath={}", manifest.source_path),
    ];
    for role in &manifest.compatible_worker_roles {
        parts.push(format!("workerRole={role}"));
    }
    for trigger in &manifest.trigger_conditions {
        parts.push(format!("trigger={trigger}"));
    }
    for tool in &manifest.required_tools {
        parts.push(format!("tool={tool}"));
    }
    for capability in &manifest.required_capabilities {
        parts.push(format!("capability={capability}"));
    }
    for (step, capabilities) in &manifest.conditional_capabilities {
        parts.push(format!("conditionalStep={step}"));
        for capability in capabilities {
            parts.push(format!("conditionalCapability={capability}"));
        }
    }
    for permission in &manifest.permission_requests {
        parts.push(format!("permission={permission}"));
    }
    if let Some(schema) = &manifest.input_schema {
        parts.push(format!("inputSchema={schema}"));
    }
    if let Some(schema) = &manifest.output_schema {
        parts.push(format!("outputSchema={schema}"));
    }
    let refs = parts.iter().map(String::as_str).collect::<Vec<_>>();
    fnv1a_hex(&refs)
}

/// A path relative to `root`, `/`-separated for a stable persisted form.
fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}
