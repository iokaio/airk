// SPDX-License-Identifier: Apache-2.0
//! Model-free startup and the ordinary cited search through the native service.
mod common;
use airk_core::service::{ControlMethod, ControlResponse, JobKind};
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
    fs::create_dir_all(binary.parent().context("fixture executable parent")?)?;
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
    let folder = service.folder();
    let found = service.ask(&["search", "offline_split_fixture", "--in", &folder])?;
    let hit = &found["results"][0];
    assert_eq!(hit["path"], "original.rs");
    assert_eq!(hit["content_hash"], format!("{:x}", Sha256::digest(SOURCE)));
    assert!(
        hit["ref"]
            .as_str()
            .is_some_and(|reference| reference.starts_with("ref_"))
    );
    assert_eq!(fs::read_to_string(root.path().join("original.rs"))?, SOURCE);
    assert!(!service.control.join("model-files-1.4").exists());
    assert!(!data.path().join("models/local").exists());
    for input in [
        json!({"query":"offline_split_fixture","mode":"vector"}),
        json!({"query":"offline_split_fixture","mode":"hybrid"}),
        json!({"query":"offline_split_fixture","semantic":true}),
    ] {
        let refused = service.request(ControlMethod::AgentTool {
            name: "search".into(),
            arguments: input.as_object().context("search arguments")?.clone(),
            scope: Some(folder.clone()),
            workspace: None,
            usage_client: airk_core::usage::ClientFamily::Unknown,
            read_attempt: common::registry::read_attempt(
                std::time::Instant::now() + airk_core::read_attempt::MAX_READ_BUDGET,
            )?,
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
        assert_eq!(error["error"]["code"], "invalid_arguments");
        assert_eq!(error["error"]["retryable"], false);
        assert!(error.get("status").is_none() && error.get("result").is_none());
    }
    service.shutdown_reviewed()?;
    Ok(())
}
