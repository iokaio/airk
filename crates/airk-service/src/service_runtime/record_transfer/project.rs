// SPDX-License-Identifier: Apache-2.0
//! Project-scoped record transfer on the private owner channel.

use super::super::tools_call::SelectionGrant;
use super::*;
use airk_core::{
    combined_reads::ResolvedSelection,
    index_catalog::{IndexId, QueryProjectId},
    workbench_records::transfer::owner::{
        ProjectRootMapping, ProjectTransfer, ProjectTransferScope, TransferRecord,
    },
};
use airk_store::service::workbench_records::transfer::{
    ExportMember, ExportRecord, ExportScope, LocatorRead,
};

pub(super) async fn respond(
    state: &Arc<State>,
    scope: ProjectTransferScope,
    request: ProjectTransfer,
) -> Result<Value> {
    let ProjectTransferScope {
        project,
        selection,
        window,
    } = scope;
    ensure!(
        selection.project_ids.as_slice() == [project],
        Refusal::PreviewChanged
    );
    let observation = if window.is_none() {
        Some(
            super::super::browser_workbench::observe(state, project, &selection)
                .await
                .map_err(|_| Refusal::PreviewChanged)?,
        )
    } else {
        None
    };
    let reference = match window {
        Some(window) => {
            let grant = state
                .windows
                .lock()
                .map_err(|_| Refusal::PreviewChanged)?
                .scope(&window.id, &window.lease)
                .map_err(|_| Refusal::PreviewChanged)?;
            ensure!(grant.selection == selection, Refusal::PreviewChanged);
            grant.selection_ref
        }
        None => {
            observation
                .as_ref()
                .context(Refusal::PreviewChanged)?
                .reference
        }
    };
    let grant = SelectionGrant {
        selection,
        scope_identity: reference.scope_identity,
        selection_ref: reference,
    };
    let listing = open_reads::listing(state, true)
        .await
        .map_err(|_| Refusal::PreviewChanged)?;
    let admitted = {
        let control = state.control_root.clone();
        let selection = grant.selection.clone();
        tokio::task::spawn_blocking(move || {
            airk_frontend::combined_frontend::observe_selection(&control, &reference, &selection)
        })
        .await??
    };
    let export_scope = project_scope(&listing, &grant, &admitted, project)?;
    let (mut result, projected) = {
        let state = state.clone();
        let grant = SelectionGrant {
            selection: grant.selection.clone(),
            ..grant
        };
        tokio::task::spawn_blocking(move || run(&state, grant, export_scope, project, request))
            .await??
    };
    let reopened = projected
        .as_ref()
        .filter(|projection| projection.container == "reopen")
        .and_then(|projection| projection.citations.first().map(|(key, _)| *key));
    if let Some(projection) = projected {
        let mut resolved = Vec::new();
        let resolver = locator::ProjectResolver {
            state,
            grant: &grant,
            listing: &listing,
            admitted: &admitted,
            mappings: &projection.mappings,
            deadline: tokio::time::Instant::now() + Duration::from_secs(15),
        };
        for (key, citations) in projection.citations {
            let mut rows = Vec::with_capacity(citations.len());
            for citation in citations {
                let resolution = resolver.resolve(key, &citation).await;
                rows.push(LocatorRead {
                    locator: citation,
                    resolution,
                });
            }
            if projection.container == "reopen" {
                result["result"]["locators"] = serde_json::to_value(rows)?;
            } else {
                resolved.push(json!({"key":key,"citations":rows}));
            }
        }
        if projection.container != "reopen" {
            result[projection.container]["citation_resolutions"] = serde_json::to_value(resolved)?;
        }
    }
    let gate = state
        .catalog_gate
        .as_ref()
        .context(Refusal::PreviewChanged)?;
    let ticket = gate
        .begin_issue(
            grant.selection.namespace,
            grant.selection.expected_catalog_revision,
        )
        .map_err(|_| Refusal::PreviewChanged)?;
    let result = gate
        .with_live_selection(ticket, &reference, || {
            if let Some(key) = reopened {
                match bind(&state.control_root)?.reopen_import(key)? {
                    Lookup::Found(_) => {}
                    Lookup::Missing => return Ok(json!({"status":"missing"})),
                    Lookup::Expired => return Ok(json!({"status":"expired"})),
                }
            }
            require_response_bound(&result)?;
            Ok(result)
        })
        .map_err(|_| Refusal::PreviewChanged)?;
    drop(observation);
    result
}

pub(super) fn project_scope(
    listing: &CatalogListing,
    grant: &SelectionGrant,
    resolved: &ResolvedSelection,
    project: QueryProjectId,
) -> Result<ExportScope> {
    ensure!(
        listing.namespace == grant.selection.namespace
            && listing.revision == Some(grant.selection.expected_catalog_revision)
            && resolved.project_ids.as_slice() == [project],
        Refusal::PreviewChanged
    );
    let workspace = listing
        .projects
        .iter()
        .find(|entry| entry.id == project)
        .map(|entry| entry.name.as_str())
        .filter(|name| airk_core::workbench_records::transfer::valid_label(name))
        .unwrap_or("Workbench");
    let members = resolved
        .members
        .iter()
        .map(|member| {
            // Stored transfer scopes hold subtree atoms, so only a group
            // without repository or exclusion rules can be exported.
            let group = listing
                .projects
                .iter()
                .find(|entry| entry.id == project)
                .ok_or(Refusal::PreviewChanged)?;
            let saved = listing
                .memberships
                .iter()
                .find(|row| row.project_id == project && row.index_id == member.index_id)
                .ok_or(Refusal::PreviewChanged)?;
            let atoms = group.subtree_atoms(saved)?.scope;
            let roots: BTreeSet<_> = atoms.iter().map(|atom| atom.source_root_id).collect();
            transfer_member(listing, member.index_id, workspace, roots, atoms)
        })
        .collect::<Result<_>>()?;
    Ok(ExportScope {
        namespace: listing.namespace,
        members,
    })
}

pub(super) fn whole_index(
    listing: &CatalogListing,
    scope: NativeScope,
    workspace: &str,
) -> Result<ExportScope> {
    use airk_core::index_catalog::{PathScope, ScopeAtom};
    let (_, _, roots) = admit_scope(listing, scope.clone())?;
    let roots: BTreeSet<_> = roots.into_iter().map(|(id, _)| id).collect();
    let atoms = roots
        .iter()
        .map(|id| ScopeAtom {
            source_root_id: *id,
            kind: PathScope::Subtree,
            path: String::new(),
        })
        .collect();
    Ok(ExportScope {
        namespace: listing.namespace,
        members: vec![transfer_member(
            listing,
            scope.index_id,
            workspace,
            roots,
            atoms,
        )?],
    })
}

fn transfer_member(
    listing: &CatalogListing,
    index_id: IndexId,
    workspace: &str,
    roots: BTreeSet<airk_core::index_catalog::SourceRootId>,
    scope: Vec<airk_core::index_catalog::ScopeAtom>,
) -> Result<ExportMember> {
    let (_, index, enabled) = admit_scope(
        listing,
        NativeScope {
            index_id,
            roots: roots.into_iter().collect(),
        },
    )?;
    Ok(ExportMember {
        index: index_id,
        origin: native_origin(
            listing.namespace,
            index_id,
            workspace.into(),
            index.name.clone(),
            enabled,
        )?,
        scope,
    })
}

pub(super) fn record(input: TransferRecord) -> ExportRecord {
    ExportRecord {
        index_id: input.index_id,
        class: input.class,
        id: input.id,
        snapshot: input.snapshot,
        kind: input.kind,
    }
}

struct Projection {
    container: &'static str,
    mappings: Vec<ProjectRootMapping>,
    citations: Vec<(
        airk_core::workbench_records::transfer::Key,
        Vec<airk_core::workbench_records::transfer::PortableLocator>,
    )>,
}

fn run(
    state: &State,
    grant: SelectionGrant,
    scope: ExportScope,
    project: QueryProjectId,
    request: ProjectTransfer,
) -> Result<(Value, Option<Projection>)> {
    let gate = state
        .catalog_gate
        .as_ref()
        .context(Refusal::PreviewChanged)?;
    let ticket = gate
        .begin_issue(
            grant.selection.namespace,
            grant.selection.expected_catalog_revision,
        )
        .map_err(|_| Refusal::PreviewChanged)?;
    let within = |operation: &mut dyn FnMut() -> Result<Value>| {
        gate.with_live_selection(ticket, &grant.selection_ref, operation)
            .map_err(|_| Refusal::PreviewChanged)?
    };
    let destination = framed_digest(
        b"airk.workbench.transfer-project-review/3",
        &[
            state.instance.as_bytes(),
            project.to_string().as_bytes(),
            grant.scope_identity.as_bytes(),
        ],
    );
    let repo = bind(&state.control_root)?;
    let result = match request {
        ProjectTransfer::PreviewExport { class } => within(&mut || {
            Ok(json!({"status":"previewed","items":repo.preview_scoped_exports(&scope,class)?}))
        })?,
        ProjectTransfer::Export {
            mut classes,
            output,
            record: selected,
            archive_origin,
        } => {
            classes.sort_by_key(|class| class.code());
            ensure!(
                selected.is_none() || archive_origin.is_none(),
                Refusal::BundleMalformed
            );
            let export = gate
                .with_live_selection(ticket, &grant.selection_ref, || match archive_origin {
                    Some(origin) => repo.export_scoped_archive(&scope, origin, classes),
                    None => repo.export_scoped(&scope, classes, selected.map(record)),
                })
                .map_err(|_| Refusal::PreviewChanged)??;
            let bytes = export.bundle.encode()?;
            let result = export.receipt();
            require_response_bound(&result)?;
            let (parent, leaf) = bundle_path(&output)?;
            publish_bundle(&parent, leaf, &bytes, |stage| {
                gate.with_live_selection(ticket, &grant.selection_ref, || {
                    repo.check_export_delivery(&export)?;
                    parent.publish_file(stage, leaf, false)
                })
                .map_err(|_| Refusal::PreviewChanged)?
            })?;
            result
        }
        ProjectTransfer::PreviewImport {
            input,
            classes,
            mappings,
        } => {
            require_mappings(&mappings)?;
            let bundle = read_bundle(&input)?;
            let result = gate
                .with_live_selection(ticket, &grant.selection_ref, || {
                    preview_bundle(state, &repo, &bundle, classes, destination)
                })
                .map_err(|_| Refusal::PreviewChanged)??;
            let projection = import_projection(&bundle, &result, "plan", mappings)?;
            return Ok((result, Some(projection)));
        }
        ProjectTransfer::ApplyImport {
            input,
            review,
            mappings,
        } => {
            require_mappings(&mappings)?;
            let bundle = read_bundle(&input)?;
            let result = within(&mut || apply_bundle(state, &repo, &bundle, review, destination))?;
            let projection = import_projection(&bundle, &result, "result", mappings)?;
            return Ok((result, Some(projection)));
        }
        ProjectTransfer::ReopenImport { key, mappings } => {
            require_mappings(&mappings)?;
            let opened = gate
                .with_live_selection(ticket, &grant.selection_ref, || repo.reopen_import(key))
                .map_err(|_| Refusal::PreviewChanged)??;
            match opened {
                Lookup::Found(item) => {
                    let citations = item
                        .locators
                        .iter()
                        .map(|row| row.locator.clone())
                        .collect();
                    return Ok((
                        json!({"status":"found","result":item}),
                        Some(Projection {
                            container: "reopen",
                            mappings,
                            citations: vec![(key, citations)],
                        }),
                    ));
                }
                Lookup::Expired => json!({"status":"expired"}),
                Lookup::Missing => json!({"status":"missing"}),
            }
        }
    };
    Ok((result, None))
}

fn require_mappings(mappings: &[ProjectRootMapping]) -> Result<()> {
    ensure!(mappings.len() <= 2048, Refusal::BundleLimit);
    Ok(())
}

fn import_projection(
    bundle: &Bundle,
    receipt: &Value,
    container: &'static str,
    mappings: Vec<ProjectRootMapping>,
) -> Result<Projection> {
    let items = receipt[container]["items"]
        .as_array()
        .context("missing import outcomes")?;
    let citations = bundle
        .items()
        .zip(items)
        .filter(|((_, facts), outcome)| {
            !facts.locators.is_empty()
                && matches!(
                    outcome["outcome"].as_str(),
                    Some("imported" | "already_imported")
                )
        })
        .map(|((item, facts), _)| (item.key(), facts.locators.clone()))
        .collect();
    Ok(Projection {
        container,
        mappings,
        citations,
    })
}
