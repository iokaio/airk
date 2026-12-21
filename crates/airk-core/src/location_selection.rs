// SPDX-License-Identifier: Apache-2.0
//! Where a read may look: stable positions, and the request that names them.
//!
//! Two vocabularies stay apart. A [`LocationRequest`] holds what a caller
//! typed. A [`LocationSet`] holds stable identities, as a folder or saved group
//! supplies them and as a reply reports them. Neither is authority: the service
//! resolves a request inside the caller's effective selection on every read.
use crate::index_catalog::{IndexId, SourceRootId, label, relative_path, unique_bounded};
use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};

/// Selectors in one request, counted separately for inclusions and exclusions.
pub const MAX_LOCATION_SELECTORS: usize = 128;
/// Positions on each side of one stable set.
pub const MAX_SET_LOCATIONS: usize = 1_024;

/// One indexed position. `path` is relative to the source root and `""` is the
/// root itself. It never carries a root alias or an absolute path.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct Location {
    pub index_id: IndexId,
    pub source_root_id: SourceRootId,
    #[serde(deserialize_with = "root_relative")]
    pub path: String,
}

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LocationMode {
    /// Every eligible descendant, across repository boundaries.
    Subtree,
    /// Files whose nearest detected repository is exactly this directory.
    Repository,
}

/// One inclusion over stable identities. A repository arm stops at nested
/// repositories and uncertain branches. Those stops belong to this arm alone:
/// an overlapping subtree arm can still include what they leave out.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct LocationArm {
    pub mode: LocationMode,
    pub at: Location,
}

/// The union of `include`, less every `exclude` subtree. An empty `include`
/// selects nothing. It never means the whole base.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocationSet {
    #[serde(deserialize_with = "set_members")]
    pub include: Vec<LocationArm>,
    #[serde(
        default,
        deserialize_with = "set_members",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub exclude: Vec<Location>,
}

/// A location as a caller names it. `path` uses the indexed spelling: literal,
/// relative to the folder, `@alias/…` below an additional root, and `.` for the
/// root itself. `folder` is a registered folder's name or ID.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct LocationSelector {
    #[serde(
        default,
        deserialize_with = "folder_name",
        skip_serializing_if = "Option::is_none"
    )]
    pub folder: Option<String>,
    #[serde(deserialize_with = "selector_path")]
    pub path: String,
}

impl LocationSelector {
    /// `[FOLDER:]PATH`, as a person or an agent writes it. A path never
    /// contains `:`, so the last one separates a folder name that may itself
    /// contain `:`.
    pub fn written(value: &str) -> Result<Self> {
        let (folder, path) = match value.rsplit_once(':') {
            Some((folder, path)) => (Some(folder), path),
            None => (None, value),
        };
        folder.map_or(Ok(()), label)?;
        indexed_path(path)?;
        Ok(Self {
            folder: folder.map(Into::into),
            path: path.into(),
        })
    }
}

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct LocationInclude {
    pub mode: LocationMode,
    pub at: LocationSelector,
}

/// How one read narrows its base. Only an absent `include` starts from the
/// whole effective base. A supplied list must name something, and one that
/// resolves to nothing fails closed. Exclusions are always subtrees.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocationRequest {
    #[serde(
        default,
        deserialize_with = "supplied_inclusions",
        skip_serializing_if = "Option::is_none"
    )]
    pub include: Option<Vec<LocationInclude>>,
    #[serde(
        default,
        deserialize_with = "selectors",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub exclude: Vec<LocationSelector>,
}

fn root_relative<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let path = String::deserialize(deserializer)?;
    relative_path(&path, true).map_err(D::Error::custom)?;
    Ok(path)
}

fn selector_path<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let path = String::deserialize(deserializer)?;
    indexed_path(&path).map_err(D::Error::custom)?;
    Ok(path)
}

/// Brackets stay legal because real directories use them.
fn indexed_path(path: &str) -> Result<()> {
    if path == "." {
        return Ok(());
    }
    relative_path(path, false)?;
    ensure!(
        !path.contains(['*', '?']) && !path.chars().any(char::is_control),
        "a location is a literal directory, not a pattern"
    );
    Ok(())
}

fn folder_name<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let name = String::deserialize(deserializer)?;
    label(&name).map_err(D::Error::custom)?;
    Ok(Some(name))
}

fn set_members<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Ord,
{
    let members = Vec::deserialize(deserializer)?;
    unique_bounded(&members, MAX_SET_LOCATIONS).map_err(D::Error::custom)?;
    Ok(members)
}

fn supplied_inclusions<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<LocationInclude>>, D::Error> {
    let include = selectors(deserializer)?;
    if include.is_empty() {
        return Err(D::Error::custom("a supplied inclusion list is empty"));
    }
    Ok(Some(include))
}

fn selectors<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Ord,
{
    let selectors = Vec::deserialize(deserializer)?;
    unique_bounded(&selectors, MAX_LOCATION_SELECTORS).map_err(D::Error::custom)?;
    Ok(selectors)
}
