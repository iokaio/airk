// SPDX-License-Identifier: Apache-2.0
//! Model-free startup and the ordinary cited search through the native service.
mod common;
use airk_core::service::{ControlMethod, ControlResponse, JobKind, ToolResponseMode};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, process::Command};

#[test]
fn single_model_free_service_starts_and_serves_default_lexical_evidence() -> Result<()> {
    ensure!(
        std::env::var_os("AIRK_BUNDLED_MODEL_DIR").is_none(),
        "model-free acceptance requires AIRK_BUNDLED_MODEL_DIR to be absent"
    );
    let owner = tempfile::tempdir()?;
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let binary = owner.path().join(airk_cli::install_files::main_name());
    fs::copy(env!("CARGO_BIN_EXE_airksvc"), &binary)?;
    let self_test = Command::new(&binary)
        .args(["__airk_role", "setup-interim", "runtime", "self-test"])
        .output()?;
    ensure!(
        self_test.status.success(),
        "model-free self-test refused: {}",
        String::from_utf8_lossy(&self_test.stderr)
    );
    let reply: Value =
        serde_json::from_slice(&self_test.stdout).context("invalid model-free self-test reply")?;
    assert_eq!(reply["protocol"], 1);
    assert_eq!(reply["self_test"], "passed");
    assert_eq!(reply["state_contract"], "airk-state/1");
    assert_eq!(reply["state_layout"], 1);
    assert_eq!(reply["foreground_dispatch"], 1);
    assert_eq!(reply["managed_reference"], 1);
    assert_eq!(reply["activation_resume"], 1);
    assert_eq!(reply["metadata_console"], 1);
    assert_eq!(reply["io_worker_threads"], 2);
    assert!(reply["index_catalog"].is_object());
    assert_eq!(fs::read_dir(owner.path())?.count(), 1);

    const SOURCE: &str = "pub fn offline_split_fixture() {}\n";
    fs::write(root.path().join("original.rs"), SOURCE)?;
    let service = common::Service::reviewed(root.path(), data.path(), "lexical");
    let resources = serde_json::to_value(service.request(ControlMethod::Resources))?;
    assert_eq!(
        resources["observation"]["schema"],
        "airk.service.resources/3"
    );
    service.job(JobKind::Index);
    let result = common::scoped_call(
        root.path(),
        data.path(),
        "lexical",
        &[
            "tools",
            "call",
            "airk_search",
            "--args",
            r#"{"query":"offline_split_fixture"}"#,
        ],
    )?;
    let body: Value = serde_json::from_str(
        result["content"][0]["text"]
            .as_str()
            .context("search reply missing")?,
    )?;
    assert_eq!(
        body["execution"],
        json!({"version":2,"requested_mode":"default","served_mode":"lexical"})
    );
    let hit = &body["hits"][0];
    assert_eq!(hit["citation"]["path"], "original.rs");
    assert_eq!(
        hit["citation"]["location"],
        json!({"Lines":{"start":1,"end":1}})
    );
    assert_eq!(
        hit["citation"]["content_hash"],
        format!("{:x}", Sha256::digest(SOURCE))
    );
    assert!(
        hit["text"]
            .as_str()
            .is_some_and(|text| text.contains("offline_split_fixture"))
    );
    assert_eq!(fs::read_to_string(root.path().join("original.rs"))?, SOURCE);
    assert!(!service.control.join("model-files-1.4").exists());
    assert!(!data.path().join("models/local").exists());
    let selection = service.window()?.tool_selection();
    for input in [
        json!({"query":"offline_split_fixture","mode":"vector"}),
        json!({"query":"offline_split_fixture","mode":"hybrid"}),
        json!({"query":"offline_split_fixture","semantic":true}),
    ] {
        let refused = service.request(ControlMethod::ToolsCall {
            selection: selection.clone(),
            tool: "airk_search".into(),
            arguments: input.as_object().context("search arguments")?.clone(),
            response_mode: ToolResponseMode::Full,
            usage_client: airk_core::usage::ClientFamily::Unknown,
            read_attempt: None,
        });
        let ControlResponse::ToolResult { result } = refused else {
            anyhow::bail!("search did not return a typed refusal");
        };
        assert_eq!(result["isError"], true, "{result}");
        let error: Value = serde_json::from_str(
            result["content"][0]["text"]
                .as_str()
                .context("search refusal missing")?,
        )
        .with_context(|| format!("search refusal was not a typed JSON result: {result}"))?;
        assert_eq!(error["error"]["code"], "invalid_native_arguments");
        assert_eq!(error["error"]["retryable"], false);
        assert_eq!(error["error"]["query_submitted"], false);
        assert!(error.get("members").is_none() && error.get("hits").is_none());
    }
    service.shutdown_reviewed()?;
    Ok(())
}
