// SPDX-License-Identifier: Apache-2.0
//! Browser transfer through the live Admin selection, never the owner pipe.

use super::*;
use crate::service_runtime::tools_call::{self, SelectionGrant};
use airk_core::{
    identity::Sha256Digest,
    index_catalog::IndexId,
    scoped_reads::SelectionOwnerKind,
    workbench_records::{WorkbenchId, transfer::Kind},
};
use airk_mcp::read_attempt::ReadAttemptContext;
use airk_store::service::workbench_records::transfer::ExportRecord;
use serde::Deserialize;

pub(in crate::service_runtime) const BROWSER_PREVIEW: &str = "workbench_records_preview";
pub(in crate::service_runtime) const BROWSER_DETAIL: &str = "workbench_record_export";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    class: RecordClass,
    scope_identity: Sha256Digest,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Detail {
    class: RecordClass,
    id: WorkbenchId,
    scope_identity: Sha256Digest,
    snapshot: Sha256Digest,
    index_id: Option<IndexId>,
    kind: Option<Kind>,
}

pub(in crate::service_runtime) async fn browser_read(
    state: &Arc<State>,
    grant: &SelectionGrant,
    tool: &str,
    arguments: serde_json::Map<String, Value>,
    context: ReadAttemptContext,
) -> ControlResponse {
    match browser_result(state, grant, tool, arguments, context).await {
        Ok(result) => ControlResponse::ToolResult {
            result: json!({"structuredContent":result,"content":[],"isError":false}),
        },
        Err(error) => {
            let code = error
                .downcast_ref::<Refusal>()
                .map_or("workbench_records_request_failed", |refusal| refusal.code());
            ControlResponse::ToolResult {
                result: json!({"isError":true,"structuredContent":{"error":{"code":code}},"content":[]}),
            }
        }
    }
}

async fn browser_result(
    state: &Arc<State>,
    grant: &SelectionGrant,
    tool: &str,
    args: serde_json::Map<String, Value>,
    context: ReadAttemptContext,
) -> Result<Value> {
    ensure!(
        grant.selection_ref.owner == SelectionOwnerKind::Admin,
        Refusal::PreviewChanged
    );
    let (class, identity, detail) = if tool == BROWSER_DETAIL {
        let input: Detail = serde_json::from_value(Value::Object(args))?;
        (input.class, input.scope_identity, Some(input))
    } else {
        let input: Preview = serde_json::from_value(Value::Object(args))?;
        (input.class, input.scope_identity, None)
    };
    ensure!(
        class != RecordClass::Conversation && identity == grant.scope_identity,
        Refusal::PreviewChanged
    );
    let listing = open_reads::listing(state, true)
        .await
        .map_err(|_| Refusal::PreviewChanged)?;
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
    ensure!(
        listing.namespace == grant.selection.namespace
            && listing.revision == Some(grant.selection.expected_catalog_revision),
        Refusal::PreviewChanged
    );
    gate.with_live_selection(ticket, &grant.selection_ref, || ())
        .map_err(|_| Refusal::PreviewChanged)?;
    let ctl = state.control_root.clone();
    let selection = grant.selection.clone();
    let reference = grant.selection_ref;
    let result = tokio::task::spawn_blocking(move || {
        let scope = match selection.project_ids.as_slice() {
            [id] => {
                let resolved = airk_frontend::combined_frontend::observe_selection(
                    &ctl, &reference, &selection,
                )
                .map_err(|_| Refusal::PreviewChanged)?;
                let grant = SelectionGrant {
                    selection: selection.clone(),
                    scope_identity: identity,
                    selection_ref: reference,
                };
                project::project_scope(&listing, &grant, &resolved, *id)?
            }
            [] => {
                let [index_id] = selection.index_ids.as_slice() else {
                    return Err(Refusal::PreviewChanged.into());
                };
                project::whole_index(
                    &listing,
                    NativeScope {
                        index_id: *index_id,
                        roots: Vec::new(),
                    },
                    "Workbench",
                )?
            }
            _ => return Err(Refusal::PreviewChanged.into()),
        };
        let repo = bind(&ctl)?;
        let value = if let Some(input) = detail {
            let index_id = input
                .index_id
                .or_else(|| {
                    let [index_id] = selection.index_ids.as_slice() else {
                        return None;
                    };
                    Some(*index_id)
                })
                .context(Refusal::PreviewChanged)?;
            let kind = input.kind.unwrap_or(if class == RecordClass::Activity {
                Kind::TrailEvent
            } else {
                Kind::Record
            });
            let export = repo.export_scoped(
                &scope,
                vec![class],
                Some(ExportRecord {
                    index_id,
                    class,
                    kind,
                    id: input.id,
                    snapshot: input.snapshot,
                }),
            )?;
            repo.check_export_delivery(&export)?;
            json!({"id":input.id,"class":class,"snapshot":input.snapshot,
                "bundle":String::from_utf8(export.bundle.encode()?)?,"scope_identity":identity})
        } else {
            json!({"items":repo.preview_scoped_exports(&scope, class)?,"scope_identity":identity})
        };
        airk_core::index_catalog::encoded_size(&value, MAX_TOOLS_CALL_RESPONSE_BYTES - 8192)
            .map_err(|_| Refusal::BundleLimit)?;
        Ok::<_, anyhow::Error>(value)
    })
    .await?;
    tools_call::require_live(&context).map_err(|_| Refusal::PreviewChanged)?;
    gate.with_live_selection(ticket, &grant.selection_ref, || result)
        .map_err(|_| Refusal::PreviewChanged)?
}
