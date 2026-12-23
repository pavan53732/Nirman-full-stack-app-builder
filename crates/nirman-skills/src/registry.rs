//! Discovery, validation, and indexing of skill packages below a skills root.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::error::SkillRegistryError;
use crate::manifest::SkillManifest;

/// Instruction text read from a `SKILL.md` body.
///
/// The text is untrusted data: it originates outside the compiled program and
/// may contain arbitrary instructions. Consumers may place it in a worker's
/// model context, but must never treat it as configuration, a permission
/// grant, or an authority, and must never execute it as code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UntrustedInstructions(String);

impl UntrustedInstructions {
    /// Borrows the instruction text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consumes the wrapper and returns the instruction text.
    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

impl AsRef<str> for UntrustedInstructions {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for UntrustedInstructions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One validated skill package discovered below the skills root.
#[derive(Debug, Clone)]
pub struct RegisteredSkill {
    manifest: SkillManifest,
    category: String,
    directory: PathBuf,
    manifest_path: PathBuf,
    instructions_path: PathBuf,
}

impl RegisteredSkill {
    /// The parsed manifest.
    #[must_use]
    pub fn manifest(&self) -> &SkillManifest {
        &self.manifest
    }

    /// The skill id declared by the manifest.
    #[must_use]
    pub fn skill_id(&self) -> &str {
        &self.manifest.skill_id
    }

    /// The first path segment below the skills root, used as the category.
    #[must_use]
    pub fn category(&self) -> &str {
        &self.category
    }

    /// The directory containing `skill.json`.
    #[must_use]
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// The `skill.json` manifest path.
    #[must_use]
    pub fn manifest_path(&self) -> &Path {
        &self.manifest_path
    }

    /// The validated path of the instruction body named by `sourcePath`.
    #[must_use]
    pub fn instructions_path(&self) -> &Path {
        &self.instructions_path
    }

    /// Reads the instruction body as untrusted data.
    ///
    /// The registry never executes these instructions. The returned value is a
    /// [`UntrustedInstructions`] so callers cannot confuse it with trusted
    /// configuration.
    ///
    /// # Errors
    ///
    /// Returns [`SkillRegistryError::Io`] when the body can no longer be read.
    pub fn read_instructions(&self) -> Result<UntrustedInstructions, SkillRegistryError> {
        let text = std::fs::read_to_string(&self.instructions_path).map_err(|source| {
            SkillRegistryError::Io {
                path: self.instructions_path.clone(),
                source,
            }
        })?;
        Ok(UntrustedInstructions(text))
    }
}

/// An id- and category-indexed, deterministically ordered set of skill
/// packages.
#[derive(Debug, Clone)]
pub struct SkillsRegistry {
    root: PathBuf,
    by_id: BTreeMap<String, RegisteredSkill>,
    by_category: BTreeMap<String, BTreeSet<String>>,
}

impl SkillsRegistry {
    /// Discovers and validates every `skill.json` below `root`.
    ///
    /// Discovery is tolerant of arbitrary depth: any directory containing a
    /// `skill.json` file is a skill package, and its category is the first
    /// path segment below `root`. Directories and instruction paths that
    /// resolve outside `root` are rejected.
    ///
    /// # Errors
    ///
    /// Returns a typed [`SkillRegistryError`] for an unreadable tree, a
    /// malformed manifest, an empty or duplicate skill id, a manifest outside
    /// a category directory, or a missing or escaping instruction body.
    pub fn discover(root: impl AsRef<Path>) -> Result<Self, SkillRegistryError> {
        let root = root.as_ref();
        let canonical_root = root
            .canonicalize()
            .map_err(|source| SkillRegistryError::Io {
                path: root.to_path_buf(),
                source,
            })?;

        let manifest_paths = collect_manifest_paths(&canonical_root)?;
        let mut by_id: BTreeMap<String, RegisteredSkill> = BTreeMap::new();
        let mut by_category: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

        for manifest_path in manifest_paths {
            let skill = load_skill(&canonical_root, &manifest_path)?;
            let skill_id = skill.manifest.skill_id.clone();
            if let Some(existing) = by_id.get(&skill_id) {
                return Err(SkillRegistryError::DuplicateSkillId {
                    skill_id,
                    first: existing.manifest_path.clone(),
                    second: manifest_path,
                });
            }
            by_category
                .entry(skill.category.clone())
                .or_default()
                .insert(skill_id.clone());
            by_id.insert(skill_id, skill);
        }

        Ok(Self {
            root: canonical_root,
            by_id,
            by_category,
        })
    }

    /// The canonicalized skills root.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Looks a skill up by id.
    #[must_use]
    pub fn get(&self, skill_id: &str) -> Option<&RegisteredSkill> {
        self.by_id.get(skill_id)
    }

    /// Whether a skill with this id is indexed.
    #[must_use]
    pub fn contains(&self, skill_id: &str) -> bool {
        self.by_id.contains_key(skill_id)
    }

    /// The category of a skill, or `None` when it is not indexed.
    #[must_use]
    pub fn category_of(&self, skill_id: &str) -> Option<&str> {
        self.by_id.get(skill_id).map(RegisteredSkill::category)
    }

    /// Number of indexed skills.
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// Whether no skills are indexed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// All skills in ascending id order.
    pub fn skills(&self) -> impl Iterator<Item = &RegisteredSkill> {
        self.by_id.values()
    }

    /// All skill ids in ascending order.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.by_id.keys().map(String::as_str)
    }

    /// All categories in ascending order.
    pub fn categories(&self) -> impl Iterator<Item = &str> {
        self.by_category.keys().map(String::as_str)
    }

    /// The skills of one category, in ascending id order.
    pub fn skills_in_category<'a>(
        &'a self,
        category: &str,
    ) -> impl Iterator<Item = &'a RegisteredSkill> + 'a {
        self.by_category
            .get(category)
            .into_iter()
            .flatten()
            .filter_map(|skill_id| self.by_id.get(skill_id))
    }
}

/// Walks `root` collecting every `skill.json` file, deterministically.
fn collect_manifest_paths(root: &Path) -> Result<Vec<PathBuf>, SkillRegistryError> {
    let mut manifests = Vec::new();
    let mut visited = HashSet::new();
    let mut stack = vec![root.to_path_buf()];

    while let Some(directory) = stack.pop() {
        let canonical = directory
            .canonicalize()
            .map_err(|source| SkillRegistryError::Io {
                path: directory.clone(),
                source,
            })?;
        if !canonical.starts_with(root) {
            return Err(SkillRegistryError::DirectoryPathEscape {
                path: canonical,
                root: root.to_path_buf(),
            });
        }
        if !visited.insert(canonical.clone()) {
            continue;
        }

        let mut entries = std::fs::read_dir(&canonical)
            .map_err(|source| SkillRegistryError::Io {
                path: canonical.clone(),
                source,
            })?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|source| SkillRegistryError::Io {
                path: canonical.clone(),
                source,
            })?;
        entries.sort_by_key(std::fs::DirEntry::file_name);

        for entry in entries {
            let path = entry.path();
            let metadata = std::fs::metadata(&path).map_err(|source| SkillRegistryError::Io {
                path: path.clone(),
                source,
            })?;
            if metadata.is_dir() {
                stack.push(path);
            } else if metadata.is_file() && entry.file_name() == std::ffi::OsStr::new("skill.json")
            {
                manifests.push(path);
            }
        }
    }

    manifests.sort();
    Ok(manifests)
}

/// Parses and validates one manifest into a [`RegisteredSkill`].
fn load_skill(root: &Path, manifest_path: &Path) -> Result<RegisteredSkill, SkillRegistryError> {
    let bytes = std::fs::read(manifest_path).map_err(|source| SkillRegistryError::Io {
        path: manifest_path.to_path_buf(),
        source,
    })?;
    let manifest: SkillManifest =
        serde_json::from_slice(&bytes).map_err(|source| SkillRegistryError::MalformedManifest {
            path: manifest_path.to_path_buf(),
            source,
        })?;

    if manifest.skill_id.trim().is_empty() {
        return Err(SkillRegistryError::EmptySkillId {
            path: manifest_path.to_path_buf(),
        });
    }

    let relative = manifest_path.strip_prefix(root).map_err(|_| {
        SkillRegistryError::ManifestNotInCategory {
            path: manifest_path.to_path_buf(),
        }
    })?;
    let mut components = relative.components();
    let category = components
        .next()
        .ok_or_else(|| SkillRegistryError::ManifestNotInCategory {
            path: manifest_path.to_path_buf(),
        })?;
    if components.next().is_none() {
        return Err(SkillRegistryError::ManifestNotInCategory {
            path: manifest_path.to_path_buf(),
        });
    }
    let category = category.as_os_str().to_string_lossy().into_owned();

    let directory = manifest_path.parent().unwrap_or(root).to_path_buf();
    let instructions_path = resolve_instructions(root, manifest_path, &manifest.source_path)?;

    Ok(RegisteredSkill {
        manifest,
        category,
        directory,
        manifest_path: manifest_path.to_path_buf(),
        instructions_path,
    })
}

/// Resolves `sourcePath` to an existing file that stays inside `root`.
fn resolve_instructions(
    root: &Path,
    manifest_path: &Path,
    source_path: &str,
) -> Result<PathBuf, SkillRegistryError> {
    if source_path.trim().is_empty() {
        return Err(SkillRegistryError::InvalidInstructionsPath {
            manifest_path: manifest_path.to_path_buf(),
            source_path: source_path.to_owned(),
        });
    }

    let declared = Path::new(source_path);
    let escapes = declared.is_absolute()
        || declared.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        });
    if escapes {
        return Err(SkillRegistryError::InstructionsPathEscape {
            manifest_path: manifest_path.to_path_buf(),
            source_path: source_path.to_owned(),
        });
    }

    let Some(directory) = manifest_path.parent() else {
        return Err(SkillRegistryError::InvalidInstructionsPath {
            manifest_path: manifest_path.to_path_buf(),
            source_path: source_path.to_owned(),
        });
    };
    let candidate = directory.join(declared);
    let canonical = match candidate.canonicalize() {
        Ok(path) => path,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(SkillRegistryError::MissingInstructions {
                manifest_path: manifest_path.to_path_buf(),
                source_path: source_path.to_owned(),
            });
        }
        Err(source) => {
            return Err(SkillRegistryError::Io {
                path: candidate,
                source,
            });
        }
    };

    if !canonical.starts_with(root) {
        return Err(SkillRegistryError::InstructionsPathEscape {
            manifest_path: manifest_path.to_path_buf(),
            source_path: source_path.to_owned(),
        });
    }
    if !canonical.is_file() {
        return Err(SkillRegistryError::MissingInstructions {
            manifest_path: manifest_path.to_path_buf(),
            source_path: source_path.to_owned(),
        });
    }

    Ok(canonical)
}
