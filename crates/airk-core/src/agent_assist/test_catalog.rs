// SPDX-License-Identifier: Apache-2.0
//! The test-run catalog (`airk.test-catalog/1`): for every language the
//! indexer lists, how its tests are recognized, what marks a test project and
//! how a runner selects a file, a class or one test. It is data compiled into
//! the product (`test_catalog.json`); correcting an entry is a data change with
//! a test, not new logic. Every indexed language has an entry, even if the
//! entry says no test convention is known (conformance test in airk-ingest).
use super::{CommandTrust, FileRole};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

pub const SCHEMA: &str = "airk.test-catalog/1";
const DATA: &str = include_str!("test_catalog.json");
/// Placeholders a command template may use; anything else is refused when the catalog loads.
const PLACEHOLDERS: [&str; 7] = [
    "project",
    "package",
    "file",
    "file_stem",
    "dir",
    "class",
    "test",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestCatalog {
    pub schema: String,
    pub entries: Vec<CatalogEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogEntry {
    pub id: String,
    pub languages: Vec<String>,
    /// Present when the languages have no test convention of their own; the entry then has nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub none: Option<String>,
    #[serde(default)]
    pub frameworks: Vec<Framework>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_paths: Option<TestPaths>,
    /// Test file stems that pair with a source stem, as templates over `{stem}`.
    #[serde(default)]
    pub pairing: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectMarker>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Commands>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<Verification>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Whether a test file's stem names its test class (C#, Java, Swift, Apex), so a class selector can be filled from it.
    #[serde(default)]
    pub class_from_stem: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Framework {
    pub id: String,
    pub name: String,
    /// Literal text that marks a test written with this framework (an attribute, a macro, a call).
    pub markers: Vec<String>,
    /// Module or namespace names whose import marks the framework.
    pub imports: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestPaths {
    /// Folder names that hold tests anywhere in a path.
    pub segments: Vec<String>,
    /// Whole file stems that mark a test file, such as Rust's `tests.rs`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// File-stem endings and beginnings that mark a test file.
    pub name_suffixes: Vec<String>,
    pub name_prefixes: Vec<String>,
    /// File extensions used only for tests (`.t`, `.bats`, `.exs`), with the dot.
    pub extensions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectMarker {
    /// File names, or `*.ext` patterns, that mark a project.
    pub files: Vec<String>,
    /// Text one of which a project file must contain to be a test project; empty means any.
    pub contains: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Commands {
    pub all: String,
    pub file: Option<String>,
    pub class: Option<String>,
    pub test: Option<String>,
}

/// How an entry was checked: on a real project by running, by reading a real project, or not yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verification {
    Verified,
    Consistent,
    Catalog,
}

impl Verification {
    pub fn trust(self) -> CommandTrust {
        match self {
            Self::Verified => CommandTrust::Verified,
            Self::Consistent => CommandTrust::Consistent,
            Self::Catalog => CommandTrust::Catalog,
        }
    }
}

/// The compiled catalog, parsed and validated once.
pub fn catalog() -> &'static TestCatalog {
    static CATALOG: OnceLock<TestCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| parse(DATA).expect("compiled test catalog is valid"))
}

/// Parse and validate catalog text: one entry for each language, known placeholders only.
pub fn parse(text: &str) -> anyhow::Result<TestCatalog> {
    let catalog: TestCatalog = serde_json::from_str(text)?;
    anyhow::ensure!(
        catalog.schema == SCHEMA,
        "test catalog schema must be {SCHEMA}"
    );
    let mut seen = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for entry in &catalog.entries {
        anyhow::ensure!(
            ids.insert(entry.id.as_str()),
            "duplicate catalog entry {}",
            entry.id
        );
        anyhow::ensure!(
            !entry.languages.is_empty(),
            "catalog entry {} names no language",
            entry.id
        );
        for language in &entry.languages {
            anyhow::ensure!(
                seen.insert(language.as_str()),
                "language {language} has two catalog entries"
            );
        }
        if entry.none.is_some() {
            anyhow::ensure!(
                entry.frameworks.is_empty()
                    && entry.test_paths.is_none()
                    && entry.commands.is_none()
                    && entry.project.is_none(),
                "catalog entry {} says no convention is known and still describes one",
                entry.id
            );
            continue;
        }
        anyhow::ensure!(
            entry.test_paths.is_some() && entry.verification.is_some(),
            "catalog entry {} is incomplete",
            entry.id
        );
        if let Some(commands) = &entry.commands {
            for template in [
                Some(&commands.all),
                commands.file.as_ref(),
                commands.class.as_ref(),
                commands.test.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                for name in placeholders(template) {
                    anyhow::ensure!(
                        PLACEHOLDERS.contains(&name.as_str()),
                        "catalog entry {} uses unknown placeholder {{{name}}}",
                        entry.id
                    );
                }
            }
        }
    }
    Ok(catalog)
}

fn placeholders(template: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let Some(end) = rest[start..].find('}') else {
            break;
        };
        found.push(rest[start + 1..start + end].to_owned());
        rest = &rest[start + end + 1..];
    }
    found
}

impl TestCatalog {
    pub fn entry_for(&self, language: &str) -> Option<&CatalogEntry> {
        self.entries
            .iter()
            .find(|entry| entry.languages.iter().any(|l| l == language))
    }

    /// Every language the catalog has an entry for.
    pub fn languages(&self) -> BTreeSet<&str> {
        self.entries
            .iter()
            .flat_map(|entry| entry.languages.iter().map(String::as_str))
            .collect()
    }
}

/// Last path component without its final extension, and that extension with its dot.
pub fn stem_and_extension(path: &str) -> (&str, &str) {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    }
}

impl CatalogEntry {
    /// Whether a path is a test file by this entry's naming and layout conventions.
    pub fn is_test_path(&self, path: &str) -> bool {
        let Some(paths) = &self.test_paths else {
            return false;
        };
        let (stem, extension) = stem_and_extension(path);
        let folders = path.split('/').collect::<Vec<_>>();
        let folders = &folders[..folders.len().saturating_sub(1)];
        paths
            .extensions
            .iter()
            .any(|e| e.eq_ignore_ascii_case(extension))
            || paths.names.iter().any(|name| name == stem)
            || paths
                .name_suffixes
                .iter()
                .any(|s| stem.len() > s.len() && stem.ends_with(s.as_str()))
            || paths
                .name_prefixes
                .iter()
                .any(|p| stem.len() > p.len() && stem.starts_with(p.as_str()))
            || folders.iter().any(|folder| {
                paths
                    .segments
                    .iter()
                    .any(|s| folder.eq_ignore_ascii_case(s))
            })
    }

    /// Whether a test file's stem pairs with a source file's stem by this entry's convention.
    pub fn pairs(&self, test_stem: &str, source_stem: &str) -> bool {
        !source_stem.is_empty()
            && self
                .pairing
                .iter()
                .any(|template| template.replace("{stem}", source_stem) == test_stem)
    }

    /// The first framework whose import or marker the text contains.
    pub fn framework_in(&self, text: &str) -> Option<&Framework> {
        // An import names its framework; a marker such as `describe(` is shared by several, so
        // markers decide only when no framework is imported.
        self.frameworks
            .iter()
            .find(|framework| {
                framework
                    .imports
                    .iter()
                    .any(|import| text.contains(import.as_str()))
            })
            .or_else(|| {
                self.frameworks.iter().find(|framework| {
                    framework
                        .markers
                        .iter()
                        .any(|marker| text.contains(marker.as_str()))
                })
            })
    }

    /// Whether a path names one of this entry's project files.
    pub fn is_project_file(&self, path: &str) -> bool {
        let Some(project) = &self.project else {
            return false;
        };
        let name = path.rsplit('/').next().unwrap_or(path);
        project
            .files
            .iter()
            .any(|pattern| match pattern.strip_prefix('*') {
                Some(suffix) => name.len() > suffix.len() && name.ends_with(suffix),
                None => name == pattern,
            })
    }

    pub fn trust(&self) -> CommandTrust {
        self.verification
            .map_or(CommandTrust::Catalog, Verification::trust)
    }
}

/// Fill a command template. Refuses (None) when a placeholder has no value: no command without confidence.
pub fn expand(template: &str, values: &BTreeMap<&str, String>) -> Option<String> {
    let mut out = template.to_owned();
    for name in placeholders(template) {
        out = out.replace(&format!("{{{name}}}"), values.get(name.as_str())?);
    }
    Some(out)
}

/// The role of a path, from its language's catalog entry. Languages the catalog marks as having no
/// test convention are documents or configuration and build files; everything else is source or test.
pub fn role(path: &str, language: &str) -> FileRole {
    let catalog = catalog();
    match catalog.entry_for(language) {
        Some(entry) if entry.id == "markup-docs" => FileRole::Document,
        Some(entry) if entry.id == "build-config" => {
            if matches!(
                language,
                "msbuild"
                    | "cmake"
                    | "make"
                    | "starlark"
                    | "dockerfile"
                    | "github-actions"
                    | "gitlab-ci"
                    | "project-manifest"
            ) {
                FileRole::Build
            } else {
                FileRole::Configuration
            }
        }
        Some(entry) if entry.is_test_path(path) => FileRole::Test,
        _ => FileRole::Source,
    }
}
