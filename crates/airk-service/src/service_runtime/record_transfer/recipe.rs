// SPDX-License-Identifier: Apache-2.0
//! Recipe records share the record repository's admission, policy and receipts.

use crate::workbench_records::{RecordRepository, RecordScope, WriteResult};
use airk_core::{
    index_catalog::IndexId,
    workbench_records::{RecipeMutation, RecordBody, RecordDraft, WorkbenchId},
};
use anyhow::Result;
use serde_json::{Value, json};

pub(in crate::service_runtime) async fn browser_recipe(
    state: &std::sync::Arc<super::State>,
    project: airk_core::index_catalog::QueryProjectId,
    input: airk_endpoint::admin_contract::local::workbench::BrowserRecipeRequest,
) -> Result<Value, &'static str> {
    use airk_core::index_catalog::PathScope;
    let [index_id] = input.selection.index_ids.as_slice() else {
        return Err("workbench_single_index_required");
    };
    if input.selection.project_ids.as_slice() != [project] {
        return Err("scoped_read_unavailable");
    }
    let listing = super::open_reads::listing(state, true).await?;
    let gate = state
        .catalog_gate
        .clone()
        .ok_or("scoped_read_unavailable")?;
    let ticket = gate
        .begin_issue(
            input.selection.namespace,
            input.selection.expected_catalog_revision,
        )
        .map_err(|_| "scoped_read_unavailable")?;
    if listing.namespace != input.selection.namespace
        || listing.revision != Some(input.selection.expected_catalog_revision)
    {
        return Err("scoped_read_unavailable");
    }
    let index_id = *index_id;
    let state = state.clone();
    tokio::task::spawn_blocking(move || {
        let (scope, definition, roots) = super::admit_scope(
            &listing,
            super::NativeScope {
                index_id,
                roots: Vec::new(),
            },
        )
        .map_err(|_| "scoped_read_unavailable")?;
        let membership = super::super::workbench_reads::subtree_memberships(&listing)
            .into_iter()
            .find(|member| member.project_id == project && member.index_id == index_id)
            .ok_or("scoped_read_unavailable")?;
        if roots.is_empty()
            || !roots.iter().all(|(root, _)| {
                membership.scope.iter().any(|atom| {
                    atom.source_root_id == *root
                        && atom.kind == PathScope::Subtree
                        && atom.path.is_empty()
                })
            })
        {
            return Err("workbench_whole_index_required");
        }
        let repo =
            super::bind(&state.control_root).map_err(|_| "workbench_records_request_failed")?;
        let destination = super::framed_digest(
            b"airk.browser.recipe-transfer/1",
            &[
                state.instance.as_bytes(),
                project.identity().as_bytes(),
                index_id.identity().as_bytes(),
            ],
        );
        gate.with_issue(ticket, || {
            let value = match input.request {
                RecipeMutation::ExportRecord {
                    id,
                    class,
                    expected_snapshot,
                } => {
                    anyhow::ensure!(class.is_recipe(), super::Refusal::BundleMalformed);
                    let origin = super::native_origin(
                        listing.namespace,
                        index_id,
                        "Workbench".into(),
                        definition.name.clone(),
                        roots,
                    )?;
                    let bundle =
                        repo.browser_transfer_detail(&scope, origin, class, id, expected_snapshot)?;
                    json!({"status":"exported","manifest":bundle.manifest(),
                        "manifest_sha256":bundle.digest(),"bundle":browser_bundle_text(&bundle)?})
                }
                RecipeMutation::ExportClasses { mut classes } => {
                    require_recipe_classes(&classes)?;
                    classes.sort_by_key(|class| class.code());
                    let export_scope = super::project::whole_index(
                        &listing,
                        super::NativeScope {
                            index_id,
                            roots: roots.iter().map(|(id, _)| *id).collect(),
                        },
                        "Workbench",
                    )?;
                    let export = repo.export_scoped(&export_scope, classes, None)?;
                    let mut receipt = export.receipt();
                    receipt["bundle"] = json!(browser_bundle_text(&export.bundle)?);
                    repo.check_export_delivery(&export)?;
                    receipt
                }
                RecipeMutation::PreviewBundle { bundle, classes } => {
                    require_recipe_classes(&classes)?;
                    let bundle = browser_bundle(&bundle)?;
                    super::preview_bundle(&state, &repo, &bundle, classes, destination)?
                }
                RecipeMutation::ApplyBundle { bundle, review } => {
                    let bundle = browser_bundle(&bundle)?;
                    super::apply_bundle(&state, &repo, &bundle, review, destination)?
                }
                request => run(&repo, &scope, index_id, request)?,
            };
            super::require_response_bound(&value)?;
            Ok(value)
        })
        .map_err(|_| "scoped_read_unavailable")?
        .map_err(|error| {
            if let Some(error) = error.downcast_ref::<airk_core::workbench_records::FormatRefusal>()
            {
                error.code()
            } else if let Some(error) =
                error.downcast_ref::<airk_core::workbench_records::transfer::Refusal>()
            {
                error.diagnostic()
            } else if error.to_string() == "record_removed" {
                "record_removed"
            } else {
                "workbench_records_request_failed"
            }
        })
    })
    .await
    .map_err(|_| "workbench_records_request_failed")?
}

const BROWSER_BUNDLE_BYTES: usize = 60 * 1024;

fn browser_bundle_text(bundle: &super::Bundle) -> Result<String> {
    let bytes = String::from_utf8(bundle.encode()?)?;
    // A download must still fit as a JSON string in a later Admin request.
    airk_core::index_catalog::encoded_size(&bytes, BROWSER_BUNDLE_BYTES)
        .map_err(|_| super::Refusal::BundleLimit)?;
    Ok(bytes)
}

fn browser_bundle(bytes: &str) -> Result<super::Bundle> {
    anyhow::ensure!(
        bytes.len() <= BROWSER_BUNDLE_BYTES,
        super::Refusal::BundleLimit
    );
    Ok(super::Bundle::decode(bytes.as_bytes())?)
}

fn require_recipe_classes(classes: &[airk_core::workbench_records::RecordClass]) -> Result<()> {
    anyhow::ensure!(
        classes.iter().all(|class| class.is_recipe()),
        super::Refusal::BundleMalformed
    );
    Ok(())
}

pub(super) fn run(
    repo: &RecordRepository,
    scope: &RecordScope,
    index_id: IndexId,
    request: RecipeMutation,
) -> Result<Value> {
    let save = |id: WorkbenchId, body: RecordBody| -> Result<Value> {
        Ok(
            match repo.save_record(scope, RecordDraft { id, index_id, body })? {
                WriteResult::RecordingOff => json!({"status":"recording_off"}),
                WriteResult::Accepted(receipt) => json!({"status":"saved","id":receipt.id,
                "saved_at_ms":receipt.saved_at_ms,"retention":receipt.retention,"capture":receipt.capture}),
            },
        )
    };
    match request {
        RecipeMutation::ExportRecord { .. }
        | RecipeMutation::ExportClasses { .. }
        | RecipeMutation::PreviewBundle { .. }
        | RecipeMutation::ApplyBundle { .. } => Err(super::Refusal::BundleMalformed.into()),
        RecipeMutation::SaveQuery { id, recipe } => save(id, RecordBody::SavedQuery { recipe }),
        RecipeMutation::SaveReadPlan { id, recipe } => {
            save(id, RecordBody::ReusableReadPlan { recipe })
        }
        RecipeMutation::PreviewRemoval { id, class } => {
            Ok(match repo.preview_recipe_removal(scope, id, class)? {
                Some(preview) => json!({"status":"previewed","preview":preview}),
                None => json!({"status":"missing"}),
            })
        }
        RecipeMutation::Remove {
            id,
            class,
            expected_snapshot,
        } => Ok(json!({
            "status": if repo.remove_recipe(scope, id, class, expected_snapshot)? { "removed" } else { "missing" }
        })),
    }
}
