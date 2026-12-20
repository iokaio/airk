// SPDX-License-Identifier: Apache-2.0
//! The folder that a tree request names, and the worker request for it.
//!
//! This is decided over one catalog listing and never reads storage. It is
//! apart from `location_tree`, whose types cross the native pipe.
use crate::{
    agent_scope::{self, CatalogListing},
    agent_workspace::{WorkspaceDefault, covers},
    group_rules::GroupFormUnavailable,
    index_catalog::{IndexDefinition, IndexId},
    location_tree::{LocationTreeMember, LocationTreeRequest, TreeFolder, TreeRefused, TreeRoot},
    read_continuation,
    read_scope::{EffectiveMember, EffectiveScope, EvidenceBase, ReadAudience, ResolvedBase},
    service_http::open_refusal,
};
use anyhow::Result;
use std::collections::BTreeSet;

/// The one folder that a base names. A tree over a group or several folders
/// waits for the shared executor, so those answer `selection_unavailable`.
///
/// `stored` is the default saved for the workspace of the base. It is used or
/// refused, never replaced by the folder that covers the workspace.
pub fn one_folder<'a>(
    listing: &'a CatalogListing,
    base: &EvidenceBase,
    stored: Option<&WorkspaceDefault>,
) -> Result<&'a IndexDefinition, &'static str> {
    let id = match (base, stored) {
        (EvidenceBase::Named { name }, _) => named_folder(listing, name)?,
        (EvidenceBase::Workspace { .. }, Some(stored)) => {
            agent_scope::validate_defaults(listing, &stored.index_ids, &stored.index_set_ids)?;
            match (stored.index_ids.as_slice(), stored.index_set_ids.as_slice()) {
                ([id], []) => *id,
                _ => return Err(GroupFormUnavailable::CODE),
            }
        }
        (EvidenceBase::Workspace { path }, None) => {
            let covering: BTreeSet<_> = listing
                .sources
                .iter()
                .filter(|source| source.enabled && covers(&source.canonical_path, path))
                .map(|source| source.index_id)
                .collect();
            match covering.into_iter().collect::<Vec<_>>().as_slice() {
                [id] => *id,
                [] => return Err(open_refusal::SCOPE_REQUIRED),
                _ => return Err(open_refusal::SCOPE_NAME_AMBIGUOUS),
            }
        }
    };
    listing
        .indexes
        .iter()
        .find(|index| index.id == id && !index.tombstone)
        .ok_or(open_refusal::SCOPE_NAME_UNKNOWN)
}

fn named_folder(listing: &CatalogListing, name: &str) -> Result<IndexId, &'static str> {
    if let Some(name) = name.strip_prefix("folder:") {
        return agent_scope::index_by_name(listing, name);
    }
    if let Some(name) = name.strip_prefix("group:") {
        agent_scope::set_by_name(listing, name)?;
        return Err(GroupFormUnavailable::CODE);
    }
    let unknown = open_refusal::SCOPE_NAME_UNKNOWN;
    match (
        agent_scope::index_by_name(listing, name),
        agent_scope::set_by_name(listing, name),
    ) {
        (Ok(id), Err(code)) if code == unknown => Ok(id),
        (Err(code), Ok(_)) if code == unknown => Err(GroupFormUnavailable::CODE),
        (Err(code), Err(other)) if code == unknown => Err(other),
        (Err(code), Err(other)) if other == unknown => Err(code),
        _ => Err(open_refusal::SCOPE_NAME_AMBIGUOUS),
    }
}

impl LocationTreeRequest {
    /// The worker request for one folder of the base, at the catalog revision
    /// of `listing`. The caller has already checked the read authority.
    pub fn member(
        &self,
        listing: &CatalogListing,
        folder: &IndexDefinition,
    ) -> Result<LocationTreeMember> {
        let limits = self.limits.settle()?;
        let request = self.digest(&limits)?;
        // A resumed request is judged by its token before any location: a base
        // that no longer resolves, such as a removed alias, has changed state.
        let located = |refused: TreeRefused| match &self.continuation {
            Some(token) => TreeRefused::from(read_continuation::unresolved(token, &request)),
            None => refused,
        };
        let mut roots: Vec<TreeRoot> = listing
            .sources
            .iter()
            .filter(|source| source.enabled && source.index_id == folder.id)
            .map(|source| TreeRoot {
                source_root_id: source.id,
                aliases: source.aliases.clone(),
            })
            .collect();
        if roots.is_empty() {
            return Err(located(TreeRefused::SelectionEmpty).into());
        }
        roots.sort_by(|one, two| one.aliases.cmp(&two.aliases));
        let spelled = TreeFolder {
            index_id: folder.id,
            name: &folder.name,
            roots: &roots,
        };
        let (include, exclude) = spelled.narrow(&self.locations).map_err(located)?;
        let parent = self
            .input
            .parent
            .as_ref()
            .map(|parent| spelled.locate(parent))
            .transpose()
            .map_err(located)?;
        let scope = EffectiveScope {
            audience: ReadAudience::Owner,
            base: ResolvedBase::Folder {
                index_id: folder.id,
            },
            availability_revision: None,
            members: vec![EffectiveMember {
                index_id: folder.id,
                source_revision: folder.source_revision,
                policy_epoch: folder
                    .policy
                    .as_ref()
                    .map_or(0, |policy| policy.epoch.get()),
                policy_digest: folder.policy.as_ref().map(|policy| policy.digest),
                include: include.clone(),
                exclude: exclude.clone(),
            }],
        }
        .canonical()?
        .digest()?;
        Ok(LocationTreeMember {
            index_id: folder.id,
            roots,
            include,
            exclude,
            parent,
            depth: self.input.depth,
            repositories_only: self.input.repositories_only,
            limit: self.input.limit,
            max_bytes: limits.max_bytes,
            scope,
            request,
            continuation: self.continuation.clone(),
        })
    }
}
