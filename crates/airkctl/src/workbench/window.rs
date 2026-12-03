// SPDX-License-Identifier: Apache-2.0
//! Canonical Workbench W4 grant matching for the command-line owners.
use airk_core::{
    combined_reads::SelectedScopeObservation, identity::Sha256Digest,
    scoped_reads::SelectionOwnerKind, service::WindowScopeSelection,
};
use std::collections::BTreeSet;

#[derive(Clone)]
pub(crate) struct GrantedScope {
    pub selection: WindowScopeSelection,
    pub identity: Sha256Digest,
}

impl GrantedScope {
    pub(crate) fn matches(&self, observation: &SelectedScopeObservation) -> bool {
        fn same_set<T: Copy + Ord>(a: &[T], b: &[T]) -> bool {
            a.len() == b.len()
                && a.iter().copied().collect::<BTreeSet<_>>() == b.iter().copied().collect()
        }
        observation.selection.owner == SelectionOwnerKind::Window
            && observation.selection.scope_identity == self.identity
            && observation.selection.catalog_revision == self.selection.expected_catalog_revision
            && same_set(&observation.index_ids, &self.selection.index_ids)
            && same_set(&observation.project_ids, &self.selection.project_ids)
    }
}
