// SPDX-License-Identifier: Apache-2.0
//! Policy format and canonical predicates; native adapters enforce reviewed authority.
use crate::{
    generated_files::{GeneratedFilesChoices, KeptFolders},
    identity::{Sha256Digest, framed_digest},
    index_catalog::{
        CatalogRevision, DenyId, IndexId, MAX_ATOMS, MAX_SOURCE_ROOTS, PathScope, ScopeAtom,
        SourceRootId, atoms, relative_path, unique_bounded,
    },
    size_exclusions::SizeExclusion,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const POLICY_SCHEMA: &str = "airk.source-policy/1";
pub const MAX_POLICY_BYTES: usize = 1024 * 1024;

/// Live source admission only. This is a lexical reservation predicate, not
/// canonical/native identity proof and not a persisted-policy validation rule.
pub fn source_root_is_reserved(path: &str) -> bool {
    native_path_components(path).any(|part| part.eq_ignore_ascii_case(".airk"))
}

/// Retained agent-edit state is never an explicit extraction/verification input.
/// All versions and unknown descendants are private; unrelated legacy `.airk`
/// administrative assets retain their existing explicit admission semantics.
pub fn retained_agent_edit_path(path: &str) -> bool {
    let mut airk = false;
    for part in native_path_components(path) {
        if airk && part.eq_ignore_ascii_case("agent-edits") {
            return true;
        }
        airk = part.eq_ignore_ascii_case(".airk");
    }
    false
}

fn native_path_components(path: &str) -> impl Iterator<Item = &str> {
    let bytes = path.as_bytes();
    let windows = path.starts_with("\\\\")
        || bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\');
    path.split(move |c| c == '/' || windows && c == '\\')
        .filter(|part| !part.is_empty())
}

/// Whether an automatic exclusion for size takes something of a kept place.
fn conflicts(deny: &DenyRule, kept: &KeptFolders) -> bool {
    deny.reason == DenyReason::Size && deny.source_root_id == kept.root() && kept.meets(&deny.path)
}

mod left_out;
mod mutation;
pub use left_out::{
    LeftOutFolder, LeftOutForSize, MAX_LISTED_FOLDERS, OversizedIndex, largest_first,
};
pub use mutation::{PolicyChange, PolicyChangePreview, SizeRule, TrimRule};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRoot {
    pub id: SourceRootId,
    /// The native adapter establishes canonical identity; this field is not proof.
    pub canonical_path: String,
    pub aliases: Vec<String>,
    pub owner: bool,
}
impl SourceRoot {
    pub fn validate(&self) -> Result<()> {
        validate_root_path(&self.canonical_path)?;
        unique_bounded(&self.aliases, 16)?;
        for alias in &self.aliases {
            ensure!(
                !alias.is_empty() && alias.len() <= 128 && !alias.chars().any(char::is_control),
                "invalid source alias"
            );
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DenyReason {
    /// The user excluded the path.
    Trim,
    /// AIRK left out a folder because the index was over a size limit
    /// (Decision 194). Only the service writes this reason.
    Size,
}

/// Syntax only. The native adapter establishes actual canonical host identity.
pub fn validate_root_path(path: &str) -> Result<()> {
    let bytes = path.as_bytes();
    let absolute = path.starts_with('/')
        || path.starts_with("\\\\")
        || bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\');
    ensure!(
        !path.is_empty() && path.len() <= 32768 && !path.contains('\0') && absolute,
        "invalid canonical source root"
    );
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DenyRule {
    pub source_root_id: SourceRootId,
    pub kind: crate::index_catalog::PathScope,
    pub path: String,
    pub rule_id: DenyId,
    pub reason: DenyReason,
    pub created_epoch: CatalogRevision,
    /// Present exactly for the reason `size`. Left out otherwise, so that
    /// policies without it keep their bytes and digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<SizeExclusion>,
}
impl DenyRule {
    fn validate_reason(&self) -> Result<()> {
        ensure!(
            (self.reason == DenyReason::Size) == self.size.is_some(),
            "a size exclusion and its sizes belong together"
        );
        let Some(size) = &self.size else {
            return Ok(());
        };
        ensure!(
            self.kind == PathScope::Subtree && relative_path(&self.path, false).is_ok(),
            "a size exclusion names one folder below a source folder"
        );
        size.validate()
    }
    pub fn atom(&self) -> ScopeAtom {
        ScopeAtom {
            source_root_id: self.source_root_id,
            kind: self.kind,
            path: self.path.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourcePolicy {
    pub schema: String,
    pub index_id: IndexId,
    pub owner_binding: Sha256Digest,
    pub namespace: String,
    pub collection: String,
    pub epoch: CatalogRevision,
    pub roots: Vec<SourceRoot>,
    /// None means configured roots; Some([]) means no eligible sources.
    pub positive_includes: Option<Vec<ScopeAtom>>,
    pub denies: Vec<DenyRule>,
    /// What the user chose for generated files (Decision 201). Left out as long
    /// as nobody chose, so that policies without it keep their bytes and digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_files: Option<GeneratedFilesChoices>,
}
impl SourcePolicy {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.schema == POLICY_SCHEMA && self.namespace == "collections-1.4",
            "unsupported source policy format"
        );
        ensure!(
            !self.collection.is_empty()
                && self.collection.len() <= 128
                && !matches!(self.collection.as_str(), "." | "..")
                && self
                    .collection
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
            "invalid policy collection"
        );
        ensure!(
            !self.roots.is_empty() && self.roots.len() <= MAX_SOURCE_ROOTS,
            "invalid policy root capacity"
        );
        ensure!(
            self.denies.len() <= MAX_ATOMS,
            "policy deny capacity exceeded"
        );
        let mut ids = BTreeSet::new();
        let mut paths = BTreeSet::new();
        let mut aliases = BTreeSet::new();
        for root in &self.roots {
            root.validate()?;
            ensure!(
                ids.insert(root.id) && paths.insert(&root.canonical_path),
                "duplicate policy source identity"
            );
            for alias in &root.aliases {
                ensure!(aliases.insert(alias), "ambiguous policy source alias");
            }
        }
        if let Some(includes) = &self.positive_includes {
            atoms(includes)?;
            ensure!(
                includes
                    .iter()
                    .all(|atom| ids.contains(&atom.source_root_id)),
                "policy include refers to unknown root"
            );
        }
        let mut denies = BTreeSet::new();
        let mut predicates = BTreeSet::new();
        for deny in &self.denies {
            let atom = deny.atom();
            atom.validate()?;
            deny.validate_reason()?;
            ensure!(
                ids.contains(&deny.source_root_id)
                    && denies.insert(deny.rule_id)
                    && predicates.insert(atom),
                "invalid or duplicate policy deny"
            );
            ensure!(
                deny.created_epoch <= self.epoch,
                "policy deny belongs to a future epoch"
            );
        }
        if let Some(choices) = &self.generated_files {
            choices.validate()?;
            for kept in &choices.kept {
                ensure!(
                    ids.contains(&kept.root()),
                    "a kept folder refers to an unknown root"
                );
                ensure!(
                    !self.denies.iter().any(|deny| conflicts(deny, kept)),
                    "a size exclusion and a kept folder lie in each other"
                );
            }
        }
        ensure!(
            crate::index_catalog::encoded_size(self, MAX_POLICY_BYTES)? <= MAX_POLICY_BYTES,
            "source policy exceeds byte budget"
        );
        Ok(())
    }
    pub fn identity(&self) -> Result<Sha256Digest> {
        self.validate()?;
        Ok(framed_digest(
            b"airk/source-policy/1",
            &[&serde_json::to_vec(self)?],
        ))
    }
    /// Pure predicate only. Capture/read/delivery adapters must separately bind
    /// roots and revision fences before this can confer any native authority.
    pub fn allows_canonical(&self, root: SourceRootId, path: &str) -> bool {
        if crate::index_catalog::relative_path(path, false).is_err()
            || !self.roots.iter().any(|r| r.id == root)
        {
            return false;
        }
        let included = self
            .positive_includes
            .as_ref()
            .is_none_or(|rules| rules.iter().any(|rule| rule.matches_canonical(root, path)));
        included
            && !self.denies.iter().any(|rule| {
                rule.source_root_id == root
                    && match rule.kind {
                        crate::index_catalog::PathScope::Exact => rule.path == path,
                        crate::index_catalog::PathScope::Subtree => {
                            rule.path.is_empty()
                                || rule.path == path
                                || path
                                    .strip_prefix(&rule.path)
                                    .is_some_and(|tail| tail.starts_with('/'))
                        }
                    }
            })
    }
}
