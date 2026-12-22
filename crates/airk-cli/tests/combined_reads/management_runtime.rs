// SPDX-License-Identifier: Apache-2.0
//! The agent's result and argument validation across the native pipe and MCP.

use super::super::*;

#[tokio::test]
async fn agent_replies_ignore_legacy_headers_and_refuse_legacy_arguments() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    at_rest(&fixture, &[0]).await?;
    let index = fixture.indexes[0].to_string();
    let mut full = McpSession::start_transport(http::HttpMcpSession::start_configured_with_mode(
        &fixture.control,
        &index,
        Some("full"),
    )?)?;
    let mut terse = McpSession::start_transport(http::HttpMcpSession::start_configured_with_mode(
        &fixture.control,
        &index,
        Some("terse"),
    )?)?;

    for (step, (tool, arguments)) in [
        ("search", json!({"query":"wb_probe","kind":"definition"})),
        (
            "related_code",
            json!({"target":"wb_trace_leaf","focus":"callers"}),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let id = 20 + step as u64 * 4;
        let full_reply = full.call_mcp(id, tool, arguments.clone())?;
        let terse_reply = terse.call_mcp(id, tool, arguments.clone())?;
        let complete = agent_parity_body(&full_reply["result"])?;
        assert_eq!(agent_parity_body(&terse_reply["result"])?, complete);
        assert_eq!(
            agent_parity_body(&full.pipe(&fixture, tool, &arguments).await?)?,
            complete
        );
        assert_eq!(complete["status"]["coverage"], "complete");
        assert_eq!(
            complete["status"]["members"][0]["index_id"],
            json!(fixture.indexes[0])
        );
        for (offset, (session, mode)) in [(&mut full, "terse"), (&mut terse, "full")]
            .into_iter()
            .enumerate()
        {
            let mut explicit = arguments.clone();
            explicit["response_mode"] = json!(mode);
            let refusal = session.call_mcp(id + 1 + offset as u64, tool, explicit.clone())?;
            http::assert_agent_argument_refused(&refusal, "response_mode")?;
            let piped = session.pipe(&fixture, tool, &explicit).await?;
            assert_eq!(
                agent_parity_body(&piped)?,
                agent_parity_body(&refusal["result"])?
            );
        }
    }
    http::assert_open_read_refused(&full.call_mcp(
        98,
        "find_code",
        json!({"query":"wb_probe"}),
    )?)?;
    Ok(())
}
