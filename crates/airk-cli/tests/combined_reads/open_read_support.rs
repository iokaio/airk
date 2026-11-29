// SPDX-License-Identifier: Apache-2.0
//! Open reads through the tokenless HTTPS MCP session and the pipe.
use super::*;

/// U110: the HTTPS MCP form of a combined read naming its member index:
/// `project_ids` and `member_availability` removed (an open read has no
/// project narrowing, and a combined argument would send a one-index open
/// read to the combined backend, which refuses it) and its `index_ids` left
/// in place, where the tokenless MCP session takes them as the call's scope.
/// Every other argument is unchanged, so a one-index read takes the
/// single-index backend.
pub(super) fn open_arguments(arguments: &Value) -> Result<Value> {
    let mut open = arguments.clone();
    let fields = open.as_object_mut().context("object arguments required")?;
    fields.remove("project_ids");
    fields.remove("member_availability");
    Ok(open)
}

/// The same open read through the pipe (M3 `ToolSelection::Open`, the path
/// `airkctl tools call --index` takes): the MCP arguments' `index_ids` become
/// the selection and every other argument is sent unchanged.
pub(super) async fn open_pipe(f: &Fixture, tool: &str, mcp_arguments: &Value) -> Result<Value> {
    let mut arguments = mcp_arguments.clone();
    let named = arguments
        .as_object_mut()
        .context("object arguments required")?
        .remove("index_ids")
        .context("open read names no index scope")?;
    let ids: Vec<String> = serde_json::from_value(named)?;
    pipe_read(
        f,
        http::Scope::indexes(ids).open_selection(),
        tool,
        &arguments,
    )
    .await?
    .map_err(|refused| anyhow::anyhow!("open pipe read of {tool} refused: {refused}"))
}

/// U110: one read through the tokenless HTTPS MCP session and the same open
/// read through the pipe, compared in full. The MCP arguments are
/// [`open_arguments`]; with no `index_ids` of their own the session's scope
/// names the indexes on both sides. Returns the MCP JSON-RPC reply.
#[cfg(feature = "local-inference")]
pub(super) async fn mcp_matches_open_pipe(
    f: &Fixture,
    mcp: &mut McpSession,
    id: u64,
    tool: &str,
    arguments: &Value,
    label: &str,
) -> Result<Value> {
    let tool = airk_core::tool_names::public_name_of_native(tool).unwrap_or(tool);
    let open = open_arguments(arguments)?;
    let wire = mcp.call(id, tool, open.clone())?;

    ensure!(
        wire.get("error").is_none() && wire["result"]["isError"] != true,
        "{label}: MCP read failed: {wire}"
    );
    let piped = if open.get("index_ids").is_some() {
        open_pipe(f, tool, &open).await?
    } else {
        mcp.pipe(f, tool, &open).await?
    };
    assert_parity(label, &body(&piped)?, &body(&wire["result"])?)?;
    Ok(wire)
}
