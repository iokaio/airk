// SPDX-License-Identifier: Apache-2.0
//! How Search and Map change choose, order and count their results.
//!
//! Selection applies first, then filters, ranking, order and the page. The
//! continuation is not here: its form and bindings belong to its native owner.
use crate::index_catalog::unique_bounded;
use anyhow::ensure;
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};

/// Default page sizes, and the largest page a caller may ask for.
pub const SEARCH_PAGE: usize = 8;
pub const MAP_PAGE: usize = 4;
pub const MAX_PAGE: usize = 32;
/// Values in one language or file-type list.
pub const MAX_FILTER_VALUES: usize = 32;

/// How a query's text must match.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MatchMode {
    #[default]
    Terms,
    /// Contiguous text.
    Phrase,
    /// One identifier or requirement ID.
    Exact,
}

/// What kind of hit a result is.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HitKind {
    Definition,
    Reference,
    File,
    Text,
}

/// One category per result, declared in display order. A test is `Tests`
/// whatever its language, and an unclassified file is `Misc`.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ResultCategory {
    Code,
    Tests,
    Configuration,
    Documents,
    Misc,
}

/// The evidence kinds that saved recipes and the native search and references
/// reads name. `ResultFilters::from_recipe` translates them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    Code,
    Document,
    Configuration,
    Unknown,
}

/// Values in one list combine with OR, lists combine with AND, and an excluded
/// value wins. An empty list does not filter. Extensions are literal, lower-case
/// file-name suffixes that start with a dot, such as `.d.ts`. They are compared
/// without regard to case.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ResultFilters {
    #[serde(deserialize_with = "categories", skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<ResultCategory>,
    #[serde(deserialize_with = "categories", skip_serializing_if = "Vec::is_empty")]
    pub exclude_categories: Vec<ResultCategory>,
    /// Exact indexed language labels.
    #[serde(deserialize_with = "languages", skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    #[serde(deserialize_with = "extensions", skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<String>,
    #[serde(deserialize_with = "extensions", skip_serializing_if = "Vec::is_empty")]
    pub exclude_extensions: Vec<String>,
}

/// Every order is total: ties continue by relevance, then by index, source
/// root, path, original locator and evidence identity.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ResultOrder {
    #[default]
    Best,
    CodeFirst,
    DocumentsFirst,
    Category,
    Path,
}

/// How many eligible results exist. A bound or cut never reports `Exact`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResultTotal {
    Exact { count: u64 },
    AtLeast { count: u64 },
    Unknown {},
}

// The expression builder reports semantic failures against an individual
// field. Decode its filter fields first, without the native read's eager
// semantic checks. The expression formatter then uses the same validators.
pub(crate) fn deserialize_filter_fields<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<ResultFilters, D::Error> {
    #[derive(Default, Deserialize)]
    #[serde(default, deny_unknown_fields)]
    struct Fields {
        categories: Vec<ResultCategory>,
        exclude_categories: Vec<ResultCategory>,
        languages: Vec<String>,
        extensions: Vec<String>,
        exclude_extensions: Vec<String>,
    }
    let Fields {
        categories,
        exclude_categories,
        languages,
        extensions,
        exclude_extensions,
    } = Fields::deserialize(deserializer)?;
    Ok(ResultFilters {
        categories,
        exclude_categories,
        languages,
        extensions,
        exclude_extensions,
    })
}

fn categories<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<ResultCategory>, D::Error> {
    let values = Vec::deserialize(deserializer)?;
    unique_bounded(&values, MAX_FILTER_VALUES).map_err(D::Error::custom)?;
    Ok(values)
}

fn languages<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    let values = Vec::<String>::deserialize(deserializer)?;
    unique_bounded(&values, MAX_FILTER_VALUES).map_err(D::Error::custom)?;
    for value in &values {
        validate_language(value).map_err(D::Error::custom)?;
    }
    Ok(values)
}

pub(crate) fn validate_language(value: &str) -> anyhow::Result<()> {
    ensure!(
        !value.is_empty() && value.len() <= 128,
        "a language must contain 1..128 bytes"
    );
    Ok(())
}

fn extensions<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    let values = Vec::<String>::deserialize(deserializer)?;
    unique_bounded(&values, MAX_FILTER_VALUES).map_err(D::Error::custom)?;
    for value in &values {
        validate_extension(value).map_err(D::Error::custom)?;
    }
    Ok(values)
}

pub(crate) fn validate_extension(value: &str) -> anyhow::Result<()> {
    ensure!(
        value.len() <= 64
            && value.strip_prefix('.').is_some_and(|rest| !rest.is_empty())
            && !value.contains(['/', '\\', '*', '?'])
            && !value.chars().any(char::is_control)
            && value == value.to_lowercase(),
        "invalid file-type suffix"
    );
    Ok(())
}

impl ResultFilters {
    /// Whether one indexed file passes, by its saved path and language.
    pub fn matches(&self, artifact: &crate::Artifact) -> bool {
        self.admits(
            ResultCategory::of(&artifact.path, &artifact.language),
            &artifact.language,
            &artifact.path,
        )
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Whether a file of this category, language and path passes. Values in
    /// one list combine with OR, lists with AND, and an exclusion wins.
    pub fn admits(&self, category: ResultCategory, language: &str, path: &str) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
        (self.categories.is_empty() || self.categories.contains(&category))
            && !self.exclude_categories.contains(&category)
            && (self.languages.is_empty() || self.languages.iter().any(|known| known == language))
            && (self.extensions.is_empty()
                || self
                    .extensions
                    .iter()
                    .any(|suffix| name.ends_with(suffix.as_str())))
            && !self
                .exclude_extensions
                .iter()
                .any(|suffix| name.ends_with(suffix.as_str()))
    }
}

impl ResultCategory {
    /// The category of one indexed file, by its saved path and language. A test
    /// is `Tests` whatever its language. A plain or unknown language says
    /// nothing about what the file is for, so it is `Misc`, as the evidence
    /// kind `unknown` always was.
    pub fn of(path: &str, language: &str) -> Self {
        use crate::agent_assist::{FileRole, test_catalog};
        if matches!(
            language,
            "" | "text" | "plain" | "plaintext" | "unknown" | "binary"
        ) {
            return Self::Misc;
        }
        match test_catalog::role(path, language) {
            FileRole::Source => Self::Code,
            FileRole::Test => Self::Tests,
            FileRole::Configuration | FileRole::Build => Self::Configuration,
            FileRole::Document => Self::Documents,
        }
    }
}

#[cfg(test)]
mod tests;
