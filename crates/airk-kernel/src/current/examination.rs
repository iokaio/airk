// SPDX-License-Identifier: Apache-2.0
//! Which source root each scan observation belongs to, and what status says
//! about the files and folders that the index leaves out.
use crate::Kernel;
use airk_core::{
    index_catalog::{PathScope, SourceRootId},
    index_omissions::{ExaminedRoot, IndexOmissions},
    scoped_reads::SourceDescriptor,
    source_policy::SourcePolicy,
};
use airk_ingest::observations::ScanObservation;
use airk_store::{
    current::{CurrentRead, collection::source_binding_identity, source_examination::Examined},
    roots::RootConfig,
};
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// The catalog's source roots of one index, shared by every clone of its kernel.
pub(crate) type CatalogSources = Arc<std::sync::Mutex<Arc<[SourceDescriptor]>>>;

/// The ID of the root at exactly this path. The catalog and the source policy
/// both know it, and no root is guessed where they disagree.
pub(crate) fn source_id(
    root: &str,
    sources: &[SourceDescriptor],
    policy: Option<&SourcePolicy>,
) -> Option<SourceRootId> {
    let listed = sources
        .iter()
        .find(|source| source.original_root == root)
        .map(|source| source.source_root_id);
    let bound = policy
        .into_iter()
        .flat_map(|policy| &policy.roots)
        .find(|source| source.canonical_path == root)
        .map(|source| source.id);
    match (listed, bound) {
        (Some(listed), Some(bound)) => (listed == bound).then_some(listed),
        (listed, bound) => listed.or(bound),
    }
}

fn wholly_excluded(policy: Option<&SourcePolicy>, root: SourceRootId) -> bool {
    policy.is_some_and(|policy| {
        policy.denies.iter().any(|rule| {
            rule.source_root_id == root && rule.kind == PathScope::Subtree && rule.path.is_empty()
        })
    })
}

/// Every examined root of a complete scan whose identity is known. The others
/// stay never examined. `sources` and `policy` are those the scan started with.
pub(super) fn examined_sources<'a>(
    observation: &'a ScanObservation,
    sources: &[SourceDescriptor],
    policy: Option<&SourcePolicy>,
) -> BTreeMap<SourceRootId, Examined<'a>> {
    let mut examined = BTreeMap::new();
    for (alias, value) in &observation.examined {
        let id = observation
            .roots
            .get(alias)
            .and_then(|root| source_id(root, sources, policy));
        if let Some(id) = id {
            examined.entry(id).or_insert(Examined {
                boundaries: &value.boundaries,
                omitted: &value.omitted,
                in_use: Some(&value.in_use),
                skipped_links: Some(&value.skipped_links),
                generated_files: value.generated_files.as_ref(),
            });
        }
    }
    examined
}

impl Kernel {
    /// Take over the catalog's source roots of this index. The owning worker
    /// reads them with one registry call before each job. The registry refuses
    /// to change the folders of an index while one of its jobs waits or runs, so
    /// they hold until that job has published.
    pub fn observe_catalog_sources(&self, sources: Vec<SourceDescriptor>) -> Result<()> {
        let distinct = |values: BTreeSet<String>| values.len() == sources.len();
        ensure!(
            distinct(
                sources
                    .iter()
                    .map(|source| source.source_root_id.to_string())
                    .collect()
            ) && distinct(
                sources
                    .iter()
                    .map(|source| source.original_root.clone())
                    .collect()
            ),
            "repeated catalog source root"
        );
        *self
            .catalog_sources
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = sources.into();
        Ok(())
    }

    pub(crate) fn catalog_sources(&self) -> Arc<[SourceDescriptor]> {
        self.catalog_sources
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// What this publication leaves out, for a caller who may read the whole
    /// index. Absent if no complete scan has examined any of its roots. A
    /// damaged record says nothing either, and the next complete scan replaces
    /// it.
    ///
    /// Absent as well unless the saved roots are the published `roots` and a
    /// readable check record names exactly those roots under the current source
    /// policy. A root added, removed or moved since the last scan therefore
    /// hides the whole report until the next scan, which keeps or replaces the
    /// stored examinations.
    pub(super) fn index_omissions(
        &self,
        read: &CurrentRead,
        roots: &BTreeMap<String, String>,
    ) -> Option<IndexOmissions> {
        let saved = RootConfig::load(self.store.directory(), &self.root_id()).ok()?;
        let record = read.reconciliation().ok()??;
        let published = read.collection_state().ok()??.configuration.roots;
        let policy_digest = self.source_policy_digest().ok()?;
        if saved.roots != published
            || saved.roots != *roots
            || record.sources != source_binding_identity(&saved.roots, policy_digest)
        {
            return None;
        }
        let boundaries = read.source_boundaries().ok()?;
        let omitted = read.omitted_files().ok()?;
        let in_use = read.in_use_files().ok()?;
        let skipped_links = read.skipped_links().ok()?;
        let policy = self.source_policy_for_work().ok()?;
        let policy = policy.as_deref();
        let catalog = self.catalog_sources();
        let sources = self.scoped_sources().unwrap_or(&catalog);
        let primary = self.root_id();
        let mut examined = Vec::new();
        let mut unexamined = 0;
        let mut seen = BTreeSet::new();
        let named = roots
            .iter()
            .map(|(alias, root)| (alias.as_str(), root.as_str()));
        for (alias, root) in std::iter::once(("", primary.as_str())).chain(named) {
            let id = source_id(root, sources, policy);
            if id.is_some_and(|id| !seen.insert(id) || wholly_excluded(policy, id)) {
                continue;
            }
            match id.and_then(|id| Some((id, boundaries.get(&id)?, omitted.get(&id)?))) {
                Some((id, boundaries, omitted)) => examined.push(ExaminedRoot {
                    alias,
                    boundaries,
                    omitted,
                    in_use: in_use.get(&id),
                    skipped_links: skipped_links.get(&id),
                }),
                None => unexamined += 1,
            }
        }
        (!examined.is_empty()).then(|| IndexOmissions::of(&examined, unexamined))
    }
}

#[cfg(test)]
mod tests;
