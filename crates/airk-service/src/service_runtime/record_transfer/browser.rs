// SPDX-License-Identifier: Apache-2.0
//! Browser transfer through the live Admin selection, never the owner pipe.

use super::*;
use crate::service_runtime::tools_call::{self, SelectionGrant};
use airk_core::{
    identity::Sha256Digest, scoped_reads::SelectionOwnerKind, workbench_records::WorkbenchId,
};
use airk_mcp::read_attempt::ReadAttemptContext;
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
        Err(error)
            if error.downcast_ref::<Refusal>() == Some(&Refusal::MultiIndexExportUnavailable) =>
        {
            let message = airk_core::workbench_records::transfer::MULTI_INDEX_EXPORT_MESSAGE;
            ControlResponse::ToolResult {
                result: json!({
                    "isError": true, "structuredContent": {"error":{"code":Refusal::MultiIndexExportUnavailable.code(),"message":message}},
                    "content":[{"type":"text","text":message}]
                }),
            }
        }
        Err(error) => tools_call::failed(&error),
    }
}

async fn browser_result(
    state: &Arc<State>,
    grant: &SelectionGrant,
    tool: &str,
    args: serde_json::Map<String, Value>,
    context: ReadAttemptContext,
) -> Result<Value> {
    let [index] = grant.selection.index_ids.as_slice() else {
        anyhow::bail!("workbench_single_index_required")
    };
    ensure!(
        grant.selection_ref.owner == SelectionOwnerKind::Admin
            && grant.selection.project_ids.is_empty(),
        "browser whole-index record selection required"
    );
    let (class, identity, detail) = if tool == BROWSER_DETAIL {
        let input: Detail = serde_json::from_value(Value::Object(args))?;
        (
            input.class,
            input.scope_identity,
            Some((input.id, input.snapshot)),
        )
    } else {
        let input: Preview = serde_json::from_value(Value::Object(args))?;
        (input.class, input.scope_identity, None)
    };
    ensure!(identity == grant.scope_identity, Refusal::PreviewChanged);
    let listing = open_reads::listing(state, true)
        .await
        .map_err(|code| anyhow::anyhow!(code))?;
    let gate = state
        .catalog_gate
        .as_ref()
        .context("Workbench catalog unavailable")?;
    let ticket = gate.begin_issue(
        grant.selection.namespace,
        grant.selection.expected_catalog_revision,
    )?;
    ensure!(
        listing.namespace == grant.selection.namespace
            && listing.revision == Some(grant.selection.expected_catalog_revision),
        Refusal::PreviewChanged,
    );
    gate.with_live_selection(ticket, &grant.selection_ref, || ())?;
    let scope = NativeScope {
        index_id: *index,
        roots: Vec::new(),
    };
    let control = state.control_root.clone();
    let result = tokio::task::spawn_blocking(move || {
        let (scope, definition, roots) = admit_scope(&listing, scope)?;
        let repo = bind(&control)?;
        let value = match detail {
            Some((id, snapshot)) => {
                let origin = native_origin(listing.namespace, definition.id, "Workbench".into(), definition.name.clone(), roots)?;
                let bundle = repo.browser_transfer_detail(&scope, origin, class, id, snapshot)?;
                json!({"id":id,"class":class,"snapshot":snapshot,
                    "bundle":String::from_utf8(bundle.encode()?)?,"scope_identity":identity})
            }
            None => json!({"items":repo.browser_transfer_preview(&scope, class)?,"scope_identity":identity}),
        };
        // The catalog and request deadline are checked again before release.
        airk_core::index_catalog::encoded_size(&value, MAX_TOOLS_CALL_RESPONSE_BYTES - 8192)
            .map_err(|_| Refusal::BundleLimit)?;
        Ok::<_, anyhow::Error>(value)
    }).await?;
    tools_call::require_live(&context)?;
    gate.with_live_selection(ticket, &grant.selection_ref, || result)?
}
