// SPDX-License-Identifier: Apache-2.0
//! Native and editor response modes, with Trim refusals on loopback MCP.

use super::super::*;

#[tokio::test]
async fn management_runtime_editor_response_default_yields_to_explicit_mode() -> Result<()> {
    let fixture = Fixture::with_runtime_topology(false, 3, None, false, false, true)?;
    let _service = fixture.start().await?;
    set_agent_tool(&fixture.control, "tools.related.enabled", true).await?;
    let scope = http::Scope::indexes([fixture.indexes[0]]);
    let control = &fixture.control;
    let mut full = McpSession::start_transport(
        &fixture,
        http::HttpMcpSession::start_with_mode(control, scope.clone(), Some("full"))?,
    )?;
    let mut terse = McpSession::start_transport(
        &fixture,
        http::HttpMcpSession::start_with_mode(control, scope, Some("terse"))?,
    )?;
    let mut editor = AgentParitySession::start(&fixture)?;
    let index = fixture.indexes[0].to_string();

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
            // Find has one reply, the full one, so a shorter one is refused by
            // every route instead of being ignored.
            let served = tool != "find_code" || mode == "full";
            let overridden = override_session.request(
                id,
                "tools/call",
                json!({"name":tool,"arguments":explicit}),
            )?;
            http::assert_open_read_refused(&overridden)?;
            let selected = default_session.request(
                id + 1,
                "tools/call",
                json!({"name":tool,"arguments":args}),
            )?;
            http::assert_open_read_refused(&selected)?;
            let native = override_session.pipe(&fixture, tool, &explicit).await?;
            ensure!((native["isError"] != true) == served, "{label}: {native}");
            let native = body(&native)?;
            ensure!(
                served || native["error"]["code"] == "invalid_arguments",
                "{label}: {native}"
            );

            let invoked = editor.call(json!({"invoke":{
                "argv":["tools","call",tool,"--index",index,"--args",explicit.to_string()],
                "deadline_ms":15000
            }}))?;
            ensure!(
                invoked["status"] == "invoked"
                    && invoked["exit_code"] == json!(i32::from(!served)),
                "{invoked}"
            );
            let result: Value =
                serde_json::from_str(invoked["stdout"].as_str().context("I2 stdout missing")?)?;
            assert_parity(&format!("{label} I2"), &native, &body(&result)?)?;
        }
    }
    Ok(())
}
