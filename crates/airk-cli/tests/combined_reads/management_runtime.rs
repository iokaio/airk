// SPDX-License-Identifier: Apache-2.0
//! Native response modes, with Trim refusals on loopback MCP.

use super::super::*;

#[tokio::test]
async fn explicit_response_modes_answer_natively_and_stay_refused_on_mcp() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    set_agent_tool(&fixture.control, "tools.related.enabled", true).await?;
    let index = fixture.indexes[0].to_string();
    let selection = http::Scope::indexes([&index]).open_selection();
    let control = &fixture.control;
    let mut full = McpSession::start_transport(
        &fixture,
        http::HttpMcpSession::start_configured_with_mode(control, &index, Some("full"))?,
    )?;
    let mut terse = McpSession::start_transport(
        &fixture,
        http::HttpMcpSession::start_configured_with_mode(control, &index, Some("terse"))?,
    )?;

    for (case, (tool, args)) in [
        (
            "find_code",
            json!({"query":"wb_probe","kind":"definition","path":"api/probe.rs","reply_detail":"rich"}),
        ),
        ("related_code", json!({"target":"wb_probe"})),
    ]
    .into_iter()
    .enumerate()
    {
        for (offset, mode) in [(0, "full"), (2, "terse")] {
            let id = 20 + 4 * case as u64 + offset;
            let (default_session, override_session) = if mode == "full" {
                (&mut full, &mut terse)
            } else {
                (&mut terse, &mut full)
            };
            let mut explicit = args.clone();
            explicit["response_mode"] = json!(mode);
            let label = format!("{tool} {mode}");
            let served = mode == "full";
            let mut agent_explicit = explicit.clone();
            let mut agent_default = args.clone();
            if tool == "related_code" {
                agent_explicit["focus"] = json!("callers");
                agent_default["focus"] = json!("callers");
            }
            let overridden = override_session.request(
                id,
                "tools/call",
                json!({"name":tool,"arguments":agent_explicit}),
            )?;
            let selected = default_session.request(
                id + 1,
                "tools/call",
                json!({"name":tool,"arguments":agent_default}),
            )?;
            if tool == "related_code" {
                http::assert_agent_argument_refused(&overridden, "response_mode")?;
                assert_ne!(selected["result"]["isError"], true, "{selected}");
                let answer = body(&selected["result"])?;
                assert_eq!(answer["result"]["output"]["targets"][0]["name"], "wb_probe", "{answer}");
            } else {
                http::assert_open_read_refused(&overridden)?;
                http::assert_open_read_refused(&selected)?;
            }
            let native = read_envelope(&fixture, selection.clone(), tool, &explicit).await?;
            ensure!((native["isError"] != true) == served, "{label}: {native}");
            let native = body(&native)?;
            ensure!(
                served || native["error"]["code"] == "invalid_arguments",
                "{label}: {native}"
            );
        }
    }
    Ok(())
}
