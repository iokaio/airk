// SPDX-License-Identifier: Apache-2.0
//! Native control-pipe parity between the one-shot and interactive CLI parsers.

mod common;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

#[test]
fn management_runtime_shell_preserves_every_native_reply_byte() -> Result<()> {
    let source = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let service = common::Service::reviewed(source.path(), state.path(), "runtime-shell");
    let ctl = || {
        let mut ctl = common::ctl::Ctl::new();
        ctl.arg("--service-runtime-dir")
            .arg(&service.control)
            .arg("--service-project")
            .arg(service.project.binding.to_string());
        ctl
    };
    // Help is a stable native read. The shell prints each complete content block
    // from the same result envelope that the one-shot command returns.
    let arguments = json!({"tool":"search_passages"}).to_string();
    let call = ctl()
        .args(["tools", "call", "airk_help", "--args", &arguments])
        .output()?;
    ensure!(call.status.success() && call.stderr.is_empty(), "{call:?}");
    let result: Value = serde_json::from_slice(&call.stdout)?;
    ensure!(result["isError"] != true, "{result}");
    let blocks = result["content"]
        .as_array()
        .context("native reply content")?;
    ensure!(!blocks.is_empty(), "empty native reply");

    let shell = ctl()
        .args(["tools", "shell"])
        .input(format!(
            "call airk_help {arguments}\nexit\ncall airk_help {arguments}\n"
        ))
        .output()?;
    ensure!(
        shell.status.success() && shell.stderr.is_empty(),
        "{shell:?}"
    );
    let shell = String::from_utf8(shell.stdout)?;
    let (_, output) = shell
        .split_once("airk> Result:\n")
        .context("shell tool result missing")?;
    let output = output
        .strip_suffix("airk> ")
        .context("shell exit prompt missing")?;
    let mut expected = Vec::new();
    for block in blocks {
        let shown = if block["type"] == "text" {
            let text = block["text"].as_str().context("native text block")?;
            serde_json::from_str::<Value>(text).unwrap_or_else(|_| block["text"].clone())
        } else {
            block.clone()
        };
        serde_json::to_writer_pretty(&mut expected, &shown)?;
        expected.push(b'\n');
    }
    assert_eq!(output.as_bytes(), expected, "complete native tool reply");
    service.shutdown_reviewed()
}
