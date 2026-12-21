// SPDX-License-Identifier: Apache-2.0
//! Resolve archive locators through canonical indexed file metadata.

use super::*;
use airk_core::{
    catalog_management::CatalogSource,
    identity::RevisionToken,
    service::ToolResponseMode,
    usage::ClientFamily,
    workbench_records::transfer::{
        self, Key, PortableLocator,
        owner::{DestinationMapping, ProjectRootMapping},
    },
};
use airk_store::service::workbench_records::transfer::{LocatorResolution, UnresolvedReason};
use std::collections::BTreeMap;

pub(super) async fn resolve(
    state: &Arc<State>,
    listing: &CatalogListing,
    mapping: DestinationMapping,
    result: &mut Value,
) -> Result<()> {
    let Some(locators) = result
        .pointer_mut("/result/locators")
        .and_then(Value::as_array_mut)
    else {
        return Ok(());
    };
    let scope = mapping.scope;
    let (_, index, _) = admit_scope(listing, scope.clone())?;
    let mut roots = BTreeMap::new();
    for root in mapping.roots {
        let candidate = listing.sources.iter().find(|candidate| {
            candidate.index_id == index.id
                && candidate.id == root.source_root_id
                && candidate.enabled
                && (scope.roots.is_empty() || scope.roots.contains(&candidate.id))
        });
        let candidate = candidate.context("Workbench destination root unavailable")?;
        ensure!(
            roots.insert(root.root_scope, candidate).is_none(),
            "ambiguous Workbench root mapping"
        );
    }
    let gate = state
        .catalog_gate
        .as_ref()
        .context("Workbench catalog unavailable")?;
    let ticket = gate.begin_issue(
        listing.namespace,
        listing.revision.context("Workbench catalog unavailable")?,
    )?;
    ensure!(locators.len() <= 64, Refusal::BundleLimit);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    for value in locators {
        let locator: PortableLocator = serde_json::from_value(value["locator"].clone())?;
        let resolution = match roots.get(&locator.root_scope) {
            Some(root) => tokio::time::timeout_at(deadline, resolve_one(state, root, &locator))
                .await
                .unwrap_or_else(|_| unresolved(UnresolvedReason::IndexedReadUnavailable)),
            None => unresolved(UnresolvedReason::RootMissing),
        };
        value["resolution"] = serde_json::to_value(resolution)?;
    }
    gate.check_issue(ticket)?;
    Ok(())
}

async fn resolve_one(
    state: &Arc<State>,
    root: &CatalogSource,
    locator: &PortableLocator,
) -> LocatorResolution {
    let Some(expected) = locator.content_sha256 else {
        return unresolved(UnresolvedReason::MissingHash);
    };
    let path = if root.owner {
        locator.source_relative_path.clone()
    } else if let Some(alias) = root.aliases.first() {
        format!("{alias}/{}", locator.source_relative_path)
    } else {
        return unresolved(UnresolvedReason::RootMissing);
    };
    let response = open_reads::response(
        state,
        open_reads::OpenCall {
            index_names: vec![root.index_id.to_string()],
            set_names: Vec::new(),
            workspace: None,
            configured_scope: None,
            tool: "airk_file_info".into(),
            arguments: serde_json::Map::from_iter([("path".into(), path.into())]),
            mode: ToolResponseMode::Full,
            client: ClientFamily::Workbench,
        },
    )
    .await;
    let ControlResponse::ToolResult { result } = response else {
        return unresolved(UnresolvedReason::FileMissing);
    };
    interpret(&result, root, locator, expected)
}

fn interpret(
    result: &Value,
    root: &CatalogSource,
    locator: &PortableLocator,
    expected: airk_core::identity::Sha256Digest,
) -> LocatorResolution {
    let body = result
        .get("structuredContent")
        .cloned()
        .or_else(|| serde_json::from_str(result.pointer("/content/0/text")?.as_str()?).ok());
    let Some(body) = body else {
        return unresolved(UnresolvedReason::FileMissing);
    };
    // The return path must have the requested indexed root and relative path.
    if body.pointer("/source/root").and_then(Value::as_str) != Some(root.canonical_path.as_str())
        || body
            .pointer("/source/relative_path")
            .and_then(Value::as_str)
            != Some(locator.source_relative_path.as_str())
    {
        return unresolved(UnresolvedReason::FileMissing);
    }
    let Some(hash) = body["content_hash"]
        .as_str()
        .and_then(|hash| hash.parse().ok())
    else {
        return unresolved(UnresolvedReason::FileMissing);
    };
    if expected != hash {
        return unresolved(UnresolvedReason::HashMismatch);
    }
    let Some(destination_revision) = body
        .pointer("/publication/token")
        .or(body.pointer("/read/publication/token"))
        .and_then(Value::as_str)
        .and_then(|token| token.parse::<RevisionToken>().ok())
    else {
        return unresolved(UnresolvedReason::FileMissing);
    };
    if destination_revision == locator.publication {
        LocatorResolution::ExactRevision {
            destination_revision,
        }
    } else {
        LocatorResolution::MatchingBytes {
            destination_revision,
        }
    }
}

pub(super) struct ProjectResolver<'a> {
    pub state: &'a Arc<State>,
    pub grant: &'a super::super::tools_call::SelectionGrant,
    pub listing: &'a CatalogListing,
    pub admitted: &'a airk_core::combined_reads::ResolvedSelection,
    pub mappings: &'a [ProjectRootMapping],
    pub deadline: tokio::time::Instant,
}

impl ProjectResolver<'_> {
    pub async fn resolve(&self, key: Key, locator: &PortableLocator) -> LocatorResolution {
        let root = match self.root(key, locator) {
            Ok(root) => root,
            Err(reason) => return unresolved(reason),
        };
        tokio::time::timeout_at(self.deadline, self.read(root, locator))
            .await
            .unwrap_or_else(|_| unresolved(UnresolvedReason::IndexedReadUnavailable))
    }

    fn root(
        &self,
        key: Key,
        locator: &PortableLocator,
    ) -> std::result::Result<&CatalogSource, UnresolvedReason> {
        use UnresolvedReason::*;
        let scope = locator.origin(key.origin_scope);
        let mut mappings = self
            .mappings
            .iter()
            .filter(|mapping| mapping.origin_scope == scope);
        let explicit = mappings.next();
        let member = match explicit {
            Some(mapping) => {
                if mappings.any(|other| other.index_id != mapping.index_id) {
                    return Err(AmbiguousMapping);
                }
                self.admitted.member(mapping.index_id)
            }
            None => self.admitted.members.iter().find(|member| {
                transfer::origin_scope(self.listing.namespace, member.index_id) == scope
            }),
        }
        .ok_or(IndexUnavailableInScope)?;
        let root_id = if explicit.is_some() {
            let mut roots = self.mappings.iter().filter(|mapping| {
                mapping.origin_scope == scope && mapping.root_scope == locator.root_scope
            });
            let root = roots.next().ok_or(RootMissing)?.source_root_id;
            if roots.next().is_some() {
                return Err(AmbiguousMapping);
            }
            root
        } else {
            member
                .scope
                .roots()
                .into_iter()
                .find(|root| transfer::root_scope(scope, *root) == locator.root_scope)
                .ok_or(RootMissing)?
        };
        if airk_core::index_catalog::relative_path(&locator.source_relative_path, false).is_err()
            || !member
                .scope
                .covers(&airk_core::location_selection::Location {
                    index_id: member.index_id,
                    source_root_id: root_id,
                    path: locator.source_relative_path.clone(),
                })
        {
            return Err(RootMissing);
        }
        self.listing
            .sources
            .iter()
            .find(|root| root.enabled && root.index_id == member.index_id && root.id == root_id)
            .ok_or(RootMissing)
    }

    async fn read(&self, root: &CatalogSource, locator: &PortableLocator) -> LocatorResolution {
        use super::super::tools_call;
        let Some(expected) = locator.content_sha256 else {
            return unresolved(UnresolvedReason::MissingHash);
        };
        let path = if root.owner {
            locator.source_relative_path.clone()
        } else if let Some(alias) = root.aliases.first() {
            format!("{alias}/{}", locator.source_relative_path)
        } else {
            return unresolved(UnresolvedReason::RootMissing);
        };
        let tool = "airk_file_info";
        let Ok(context) = tools_call::read_context(tool, None) else {
            return unresolved(UnresolvedReason::IndexedReadUnavailable);
        };
        let Ok(backend) = tools_call::single_selection_backend(
            self.state,
            self.grant,
            root.index_id,
            ClientFamily::Workbench,
        )
        .await
        else {
            return unresolved(UnresolvedReason::IndexedReadUnavailable);
        };
        let response = tools_call::read_through(
            backend,
            tool.into(),
            serde_json::Map::from_iter([("path".into(), path.into())]),
            ToolResponseMode::Full,
            context,
        )
        .await;
        match response {
            Ok(result) => interpret(&result, root, locator, expected),
            Err(_) => unresolved(UnresolvedReason::IndexedReadUnavailable),
        }
    }
}

fn unresolved(source_reason: UnresolvedReason) -> LocatorResolution {
    LocatorResolution::Unresolved { source_reason }
}
