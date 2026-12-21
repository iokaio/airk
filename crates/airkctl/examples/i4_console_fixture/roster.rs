// SPDX-License-Identifier: Apache-2.0
//! Two offline role clients use the production, turn-bound child route of the I4 owner.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    ffi::OsStr,
    time::{Duration, Instant},
};

pub(super) const PARENT: &str = "Review the guide with two local reviewers.";
pub(super) const READ: &str = "Check the indexed contract.";
pub(super) const WRITE: &str = "Propose release note wording.";

pub(super) fn verified_route(config: &OsStr, allowed: &OsStr) -> bool {
    let Some(config) = config
        .to_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
    else {
        return false;
    };
    let Some(servers) = config["mcpServers"].as_object() else {
        return false;
    };
    let Some((name, server)) = servers.iter().next() else {
        return false;
    };
    let tools = ["start", "send", "read", "wait", "stop", "list"]
        .map(|tool| format!("mcp__{name}__{tool}"))
        .join(",");
    let locator = std::env::var("AIRK_WORKBENCH_CHILD_PIPE").ok();
    servers.len() == 1
        && locator.is_some()
        && allowed == tools.as_str()
        && server["env"]["AIRK_WORKBENCH_CHILD_PIPE"].as_str() == locator.as_deref()
        && server["args"] == serde_json::json!(["workbench", "child-mcp"])
        && server["command"].as_str().map(std::path::Path::new)
            == std::env::current_exe()
                .ok()
                .and_then(|p| p.canonicalize().ok())
                .as_deref()
}

fn agent(args: &[&str], text: &str) -> Result<Value> {
    let mut response = Vec::new();
    let argv = ["airk", "workbench", "agent"]
        .into_iter()
        .chain(args.iter().copied())
        .map(Into::into)
        .collect();
    let mut io = airkctl::cli::Io {
        stdin: &mut text.as_bytes(),
        stdout: &mut response,
        stderr: &mut std::io::sink(),
        full_responses: false,
        read_attempt: None,
        window_scope: false,
    };
    let status = airkctl::install::with_fixture_discovery(
        || airkctl::install::Discovery::NotFound,
        || airkctl::cli::run(argv, &mut io),
    );
    let reply: Value = serde_json::from_slice(&response).context("fixture child response")?;
    ensure!(
        status == 0,
        "fixture child operation refused: {}",
        reply["outcome"]["code"]
    );
    Ok(reply["outcome"].clone())
}

pub(super) fn supervise() -> Result<()> {
    for (request, prompt) in [
        ("01010101010101010101010101010101", READ),
        ("02020202020202020202020202020202", WRITE),
    ] {
        let started = agent(
            &[
                "start",
                "--adapter",
                "claude",
                "--child-request-id",
                request,
                "--prompt-stdin",
            ],
            prompt,
        )?;
        let id = started["child"]["child_id"]
            .as_str()
            .context("missing fixture child")?;
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut cursor = None;
        loop {
            ensure!(Instant::now() < deadline, "fixture child did not settle");
            let mut args = vec!["wait", "--child-id", id, "--deadline-ms", "250"];
            if let Some(value) = cursor.as_deref() {
                args.extend(["--cursor", value]);
            }
            let page = agent(&args, "")?;
            if page["child"]["phase"] == "terminal" {
                ensure!(
                    page["child"]["terminal_kind"] == "completed",
                    "fixture child did not complete"
                );
                break;
            }
            if !page["next_cursor"].is_null() {
                cursor = Some(page["next_cursor"].to_string());
            }
        }
    }
    Ok(())
}
