// SPDX-License-Identifier: Apache-2.0
//! Catalog observations, live source reviews, agent leases and workspace defaults.
use super::{State, agent_plane, root_probes::RootProbes, tools_call};
use airk_core::{
    agent_scope::{self, CatalogListing},
    agent_workspace::{self, WorkspaceDefaults},
    catalog_management::{CatalogItem, CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES},
    group_rules::{RootObservation, RuleReview, review_live_place},
    identity::Incarnation,
    index_catalog::{MAX_SELECTION, SourceImportState},
    service::ControlResponse,
};
use airk_kernel::location_resolution::ReadSelection;
use airk_mcp::read_attempt::ReadAttemptContext;
use airk_store::service::registry::catalog::{RootLook, look_at};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// How long a listing waits for the registry, as the grant check waits.
const REGISTRY_WAIT: Duration = Duration::from_secs(2);
/// Bounds the page loops of one listing (a defensive stop, not a budget).
const MAX_LISTING_PAGES: usize = 4096;

fn refused(code: &str) -> ControlResponse {
    if code == "registry_busy" {
        return ControlResponse::registry_busy();
    }
    ControlResponse::Failure { code: code.into() }
}

/// The catalog at one revision: every index, index set and membership and,
/// with `sources`, every live index's sources. Blocking; refused unless the
/// catalog is activated and of a supported contract. A pending change retries.
fn read_listing(
    control: &Path,
    sources: bool,
    report_busy: bool,
) -> Result<CatalogListing, &'static str> {
    let unavailable = |error| {
        if report_busy && airk_store::service::registry::is_read_contention(&error) {
            "registry_busy"
        } else {
            agent_scope::SCOPE_UNAVAILABLE
        }
    };
    let mut registry = airk_store::service::registry::ServiceRegistry::open_saved_before(
        control,
        Some(Instant::now() + REGISTRY_WAIT),
    )
    .map_err(unavailable)?;
    let catalog = registry
        .catalog_state()
        .map_err(unavailable)?
        .ok_or(agent_scope::SCOPE_UNAVAILABLE)?;
    let pending = registry
        .catalog_pending_fence()
        .map_err(unavailable)?
        .is_some();
    if !catalog.activated
        || catalog.authority_contract != 1
        || catalog.policy_contract
            > airk_store::service::registry::catalog::SUPPORTED_POLICY_CONTRACT
    {
        return Err(agent_scope::SCOPE_UNAVAILABLE);
    }
    if pending {
        return Err("registry_busy");
    }
    let mut page = |kind, index_id| -> Result<Vec<CatalogItem>, &'static str> {
        let mut items = Vec::new();
        let mut after = None;
        for _ in 0..MAX_LISTING_PAGES {
            let page = registry
                .catalog_page(&CatalogPageRequest {
                    kind,
                    index_id,
                    project_id: None,
                    after: after.take(),
                    expected_catalog_revision: Some(catalog.revision),
                    limit: MAX_SELECTION,
                    max_bytes: MAX_PAGE_BYTES,
                })
                .map_err(unavailable)?;
            if page.namespace != catalog.namespace || page.revision != catalog.revision {
                return Err(agent_scope::SCOPE_UNAVAILABLE);
            }
            items.extend(page.items);
            match page.continuation {
                Some(next) => after = Some(next),
                None => return Ok(items),
            }
        }
        Err(agent_scope::SCOPE_UNAVAILABLE)
    };
    let mut listing = CatalogListing {
        namespace: catalog.namespace,
        revision: Some(catalog.revision),
        indexes: Vec::new(),
        projects: Vec::new(),
        memberships: Vec::new(),
        sources: Vec::new(),
    };
    for kind in [
        CatalogKind::Indexes,
        CatalogKind::Projects,
        CatalogKind::Memberships,
    ] {
        for item in page(kind, None)? {
            match item {
                CatalogItem::Index(index) => listing.indexes.push(index),
                CatalogItem::Project(project) => listing.projects.push(project),
                CatalogItem::Membership(membership) => listing.memberships.push(membership),
                _ => return Err(agent_scope::SCOPE_UNAVAILABLE),
            }
        }
    }
    if sources {
        let live: Vec<_> = listing
            .indexes
            .iter()
            .filter(|index| !index.tombstone)
            .map(|index| index.id)
            .collect();
        for id in live {
            for item in page(CatalogKind::Sources, Some(id))? {
                let CatalogItem::Source(source) = item else {
                    return Err(agent_scope::SCOPE_UNAVAILABLE);
                };
                listing.sources.push(source);
            }
        }
    }
    Ok(listing)
}

pub(super) async fn listing(state: &State, sources: bool) -> Result<CatalogListing, &'static str> {
    let control = state.control_root.clone();
    tokio::task::spawn_blocking(move || read_listing(&control, sources, false))
        .await
        .unwrap_or(Err(agent_scope::SCOPE_UNAVAILABLE))
}

/// Only pre-query setup exposes contention as a retryable scope read.
pub(super) async fn listing_before_query(
    state: &State,
) -> Result<CatalogListing, tools_call::SelectionRead> {
    listing_for_query(state, true).await
}

// Legacy unscoped name resolution uses the metadata roster alone.
async fn listing_for_query(
    state: &State,
    sources: bool,
) -> Result<CatalogListing, tools_call::SelectionRead> {
    let control = state.control_root.clone();
    tokio::task::spawn_blocking(move || read_listing(&control, sources, true))
        .await
        .unwrap_or(Err(agent_scope::SCOPE_UNAVAILABLE))
        .map_err(|code| {
            if code == "registry_busy" {
                tools_call::setup_refusal(
                    tools_call::RegistrySetupBusy(airk_core::service::REGISTRY_BUSY_RETRY_MS)
                        .into(),
                )
            } else {
                tools_call::SelectionRead::Refused(code)
            }
        })
}

/// The listing with every reason that holds now for the rules this read uses,
/// or nothing when no reason is new. The stored reasons come from the last full
/// scan, and a folder that is gone gets no scan, so a read of a group looks at
/// its reviewed places itself. It stores nothing.
///
/// The listing already has everything that says where to look, so nothing holds
/// the registry meanwhile. If the catalog changes, the issue and the selection
/// that the read holds since the listing end, and nothing is delivered.
///
/// A place on a drive that does not answer keeps this waiting until the read of
/// `context` ends. Nothing is opened for a read that has ended. The caller then
/// gives its own refusal for that (`evidence_read::while_awaited`), whatever this
/// returns.
pub(super) async fn review_places(
    probes: &RootProbes,
    selection: &ReadSelection<'_>,
    context: &ReadAttemptContext,
) -> Result<Option<CatalogListing>, tools_call::SelectionRead> {
    review_places_with(probes, selection, context, look_at).await
}

/// [`review_places`] with the look itself given, so that a test can hold it.
async fn review_places_with(
    probes: &RootProbes,
    selection: &ReadSelection<'_>,
    context: &ReadAttemptContext,
    look: impl Fn(&Path, &[String], &dyn Fn() -> bool) -> Option<RootLook> + Clone + Send + 'static,
) -> Result<Option<CatalogListing>, tools_call::SelectionRead> {
    let listing = selection.listing;
    let mut places: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (group, rule) in selection.rules_in_use() {
        places
            .entry((rule.at.index_id, rule.at.source_root_id))
            .or_default()
            .push((group, rule));
    }
    let mut found = Vec::new();
    for ((index_id, source), rules) in places {
        let index = (listing.indexes.iter()).find(|index| index.id == index_id && !index.tombstone);
        // While the sources change, the folder itself is not ready to read.
        if index.is_some_and(|index| index.source_import != SourceImportState::Complete) {
            continue;
        }
        let root = (listing.sources.iter())
            .find(|root| root.id == source && root.index_id == index_id && root.enabled)
            .filter(|_| index.is_some());
        let (root, directories) = match root {
            None => (RootObservation::Removed, vec![false; rules.len()]),
            Some(root) => {
                let root = PathBuf::from(&root.canonical_path);
                let paths: Vec<_> = rules.iter().map(|(_, rule)| rule.at.path.clone()).collect();
                let (at, look) = (root.clone(), look.clone());
                let seen = probes
                    .run(&root, context, move |waits| look(&at, &paths, waits))
                    .await
                    .flatten()
                    .ok_or(tools_call::SelectionRead::Refused(
                        agent_scope::SCOPE_UNAVAILABLE,
                    ))?;
                let root = seen.witness.map_or(RootObservation::Unproven, |witness| {
                    RootObservation::Present {
                        witness,
                        boundaries: None,
                    }
                });
                (root, seen.directories)
            }
        };
        for ((group, rule), exists) in rules.into_iter().zip(directories) {
            if let Some(reason) = review_live_place(rule, &root, exists) {
                found.push((group, rule.id, reason));
            }
        }
    }
    if found.is_empty() {
        return Ok(None);
    }
    let mut listing = listing.clone();
    for (group, id, review) in found {
        let rules = listing
            .memberships
            .iter_mut()
            .filter(|member| member.project_id == group)
            .flat_map(|member| &mut member.rules);
        for rule in rules.filter(|rule| rule.id == id) {
            rule.review = Some(review);
        }
        for project in listing.projects.iter_mut().filter(|at| at.id == group) {
            project.group.review.push(RuleReview { id, review });
        }
    }
    Ok(Some(listing))
}

/// Lease an agent base whose name and availability have been checked.
pub(super) fn lease(
    state: &Arc<State>,
    listing: &CatalogListing,
    base: &agent_scope::NamedScope,
) -> Result<airk_core::scoped_reads::SelectionScopeRef, agent_plane::LeaseRefused> {
    use agent_plane::LeaseRefused;
    let revision = listing.revision.ok_or(LeaseRefused::Unavailable)?;
    let identity = agent_plane::base_identity(listing.namespace, revision, base)
        .map_err(|_| LeaseRefused::Unavailable)?;
    let mut revoked = Vec::new();
    let leased = state
        .agents
        .lock()
        .map_err(|_| LeaseRefused::Unavailable)?
        .lease(state.native_caller, identity, revision, |dropped| {
            revoked.extend(super::revoke_nonces_in_gate(
                state.catalog_gate.as_ref(),
                dropped.into_nonces(),
            ));
        });
    super::revoke_scopes(state, revoked);
    leased
}
/// The service's private HTTP directory, which holds the defaults file.
fn workspace_root(state: &State) -> anyhow::Result<std::path::PathBuf> {
    let root = state.control_root.join("http-1");
    airk_ipc::endpoint::prepare_root(&root)?;
    Ok(root)
}

/// Serializes read-modify-write of the defaults file within the service.
static WORKSPACE_DEFAULTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn read_workspace_defaults(
    root: &Path,
    namespace: Incarnation,
) -> anyhow::Result<WorkspaceDefaults> {
    let Some(bytes) = airk_ipc::private_record::read_private(
        root,
        agent_workspace::FILE,
        agent_workspace::MAX_FILE_BYTES,
    )?
    else {
        return Ok(WorkspaceDefaults::empty(namespace));
    };
    let stored: WorkspaceDefaults = serde_json::from_slice(&bytes)
        .map_err(|_| anyhow::anyhow!("invalid workspace defaults file"))?;
    stored.validate()?;
    // Defaults of another catalog namespace (a recreated catalog) never apply.
    Ok(if stored.namespace == namespace {
        stored
    } else {
        WorkspaceDefaults::empty(namespace)
    })
}

/// The stored workspace defaults of `namespace`.
pub(super) async fn load_workspace_defaults(
    state: &State,
    namespace: Incarnation,
) -> anyhow::Result<WorkspaceDefaults> {
    let root = workspace_root(state)?;
    let _serial = WORKSPACE_DEFAULTS.lock().await;
    tokio::task::spawn_blocking(move || read_workspace_defaults(&root, namespace)).await?
}

/// `WorkspaceScopeDefault`: check the ids against the current catalog, then
/// set or clear the default of each folder and answer every stored default.
pub(super) async fn set_workspace_default(
    state: &Arc<State>,
    request: agent_workspace::WorkspaceScopeDefaultRequest,
) -> ControlResponse {
    let agent_workspace::WorkspaceScopeDefaultRequest {
        folders,
        index_ids,
        index_set_ids,
    } = request;
    let listing = match listing(state, false).await {
        Ok(listing) => listing,
        Err(code) => return refused(code),
    };
    if (!index_ids.is_empty() || !index_set_ids.is_empty())
        && let Err(code) = agent_scope::validate_defaults(&listing, &index_ids, &index_set_ids)
    {
        return refused(code);
    }
    let root = match workspace_root(state) {
        Ok(root) => root,
        Err(error) => return tools_call::failed(&error),
    };
    let _serial = WORKSPACE_DEFAULTS.lock().await;
    let namespace = listing.namespace;
    let written = tokio::task::spawn_blocking(move || -> anyhow::Result<WorkspaceDefaults> {
        let mut defaults = read_workspace_defaults(&root, namespace)?;
        let now = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
        defaults.apply(&folders, &index_ids, &index_set_ids, now)?;
        airk_ipc::private_record::write_private(
            &root,
            agent_workspace::FILE,
            &serde_json::to_vec(&defaults)?,
            agent_workspace::MAX_FILE_BYTES,
            true,
        )?;
        Ok(defaults)
    })
    .await;
    match written {
        Ok(Ok(defaults)) => workspace_defaults_document(defaults),
        Ok(Err(error)) => tools_call::failed(&error),
        Err(error) => tools_call::failed(&error.into()),
    }
}

/// `WorkspaceScopeDefaults`: every stored default of the current catalog.
pub(super) async fn workspace_defaults_response(state: &Arc<State>) -> ControlResponse {
    let listing = match listing(state, false).await {
        Ok(listing) => listing,
        Err(code) => return refused(code),
    };
    match load_workspace_defaults(state, listing.namespace).await {
        Ok(defaults) => workspace_defaults_document(defaults),
        Err(error) => tools_call::failed(&error),
    }
}

fn workspace_defaults_document(defaults: WorkspaceDefaults) -> ControlResponse {
    ControlResponse::WorkspaceScopeDefaults(agent_workspace::WorkspaceScopeDefaultsResult {
        entries: defaults.entries,
    })
}

#[cfg(test)]
mod retained_source_tests {
    use super::*;
    use airk_core::{
        index_catalog::{IndexId, SourceRootId},
        service::ProjectRegistration,
    };

    #[test]
    fn clean_break_rejects_predecessor_workspace_defaults() -> anyhow::Result<()> {
        let original = airk_host::test_support::tempdir()?;
        let successor = airk_host::test_support::tempdir()?;
        let first = super::super::first_start::ensure_catalog(
            airk_store::service::ServiceLease::acquire(original.path())?,
        )?;
        let next = super::super::first_start::ensure_catalog(
            airk_store::service::ServiceLease::acquire(successor.path())?,
        )?;
        let workspace = "/fixture/workspace";
        let index = IndexId::from_identity(Incarnation::from_bytes([42; 16]));
        let backing = ProjectRegistration::new(
            workspace.into(),
            "/fixture/old-data".into(),
            "project".into(),
        )?;
        let connection = rusqlite::Connection::open(first.root().join("service-1.4.sqlite3"))?;
        connection.execute(
            "INSERT INTO index_definitions VALUES(?1,?2,NULL,?3,?4,'collections-1.4',?5,'Old index',1,1,0,NULL,0,'complete')",
            rusqlite::params![
                index.to_string(),
                backing.binding.to_string(),
                backing.root,
                backing.data_root,
                backing.collection,
            ],
        )?;
        drop(connection);
        let old = read_listing(first.root(), true, false).map_err(anyhow::Error::msg)?;
        let new = read_listing(next.root(), true, false).map_err(anyhow::Error::msg)?;
        assert_ne!(old.namespace, new.namespace);
        assert!(new.indexes.is_empty());
        assert!(new.projects.is_empty());
        assert!(new.sources.is_empty());

        let defaults_root = first.root().join("http-1");
        airk_ipc::endpoint::prepare_root(&defaults_root)?;
        let mut defaults = WorkspaceDefaults::empty(old.namespace);
        defaults.apply(&[workspace.to_owned()], &[index], &[], 100)?;
        let raw = serde_json::to_vec(&defaults)?;
        airk_ipc::private_record::write_private(
            &defaults_root,
            agent_workspace::FILE,
            &raw,
            agent_workspace::MAX_FILE_BYTES,
            false,
        )?;
        let stored = read_workspace_defaults(&defaults_root, old.namespace)?;
        let entry = stored
            .matching(workspace)
            .expect("predecessor workspace default");
        assert_eq!(
            agent_scope::resolve(
                &old,
                agent_scope::Requested::Defaults {
                    indexes: &entry.index_ids,
                    sets: &entry.index_set_ids,
                },
            )
            .map_err(anyhow::Error::msg)?,
            [index],
        );
        // The same intact file, even if present, cannot bind the second catalog.
        assert_eq!(
            read_workspace_defaults(&defaults_root, new.namespace)?,
            WorkspaceDefaults::empty(new.namespace),
        );
        assert!(agent_scope::index_by_name(&new, &index.to_string()).is_err());
        assert_eq!(
            std::fs::read(defaults_root.join(agent_workspace::FILE))?,
            raw
        );

        Ok(())
    }

    #[test]
    fn historical_retained_sources_refuse_the_real_open_catalog_listing() -> anyhow::Result<()> {
        for variant in ["ordinary", "source", "root"] {
            let owner = airk_host::test_support::tempdir()?;
            let lease = airk_store::service::ServiceLease::acquire(owner.path())?;
            let lease = super::super::first_start::ensure_catalog(lease)?;
            let control = lease.root();
            let connection = rusqlite::Connection::open(control.join("service-1.4.sqlite3"))?;
            let index = IndexId::from_identity(Incarnation::from_bytes([91; 16]));
            let source = SourceRootId::from_identity(Incarnation::from_bytes([92; 16]));
            let archive = "/fixture/.airk/agent-edits/v1/private-transaction";
            let root = if variant == "root" {
                archive
            } else {
                "/fixture/source"
            };
            let source_path = if variant == "source" {
                archive
            } else {
                "/fixture/source"
            };
            let backing = ProjectRegistration::new(
                root.into(),
                "/fixture/.airk/data".into(),
                "archive-read".into(),
            )?;
            connection.execute("INSERT INTO index_definitions VALUES(?1,?2,NULL,?3,?4,'collections-1.4',?5,'Fixture',1,1,0,NULL,0,'complete')",
                rusqlite::params![index.to_string(), backing.binding.to_string(), backing.root, backing.data_root, backing.collection])?;
            connection.execute(
                "INSERT INTO index_sources VALUES(?1,?2,?3,1,1)",
                rusqlite::params![source.to_string(), index.to_string(), source_path],
            )?;
            if variant == "ordinary" {
                let ordinary = read_listing(control, true, false).map_err(anyhow::Error::msg)?;
                assert_eq!(ordinary.sources.len(), 1);
                assert_eq!(ordinary.sources[0].canonical_path, "/fixture/source");
            } else {
                assert!(
                    matches!(
                        read_listing(control, variant == "source", false),
                        Err(agent_scope::SCOPE_UNAVAILABLE)
                    ),
                    "historical {variant} must refuse"
                );
            }
            assert_eq!(
                connection.query_row(
                    "SELECT backing_root FROM index_definitions WHERE id=?1",
                    [index.to_string()],
                    |row| row.get::<_, String>(0)
                )?,
                root
            );
            assert_eq!(
                connection.query_row(
                    "SELECT canonical_path FROM index_sources WHERE id=?1",
                    [source.to_string()],
                    |row| row.get::<_, String>(0)
                )?,
                source_path
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
