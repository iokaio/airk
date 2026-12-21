// SPDX-License-Identifier: Apache-2.0
//! Actual native retry refusals, with the public MCP admission boundary.
use super::*;

fn hold_current_gate(path: &Path) -> Result<fs::File> {
    let file = fs::OpenOptions::new().read(true).write(true).open(path)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

#[tokio::test]
async fn single_required_member_busy_read_keeps_its_exact_retry_basis() -> Result<()> {
    let f = Fixture::new(false)?;
    let _service = f.start().await?;
    let backend = f.resolve(&f.session).await?;
    let mut mcp = McpSession::start(&f)?;
    let arguments = json!({"project_ids":[f.projects[0]],"index_ids":[f.indexes[0]],"member_availability":"require",
        "path":"api/policy.md","start_line":1,"end_line":1,"max_bytes":4096,
        "verification":"off","response_mode":"full"});
    let warm = native_read(backend.as_ref(), "airk_read_file", &arguments).await?;
    ensure!(warm["isError"] != true, "warm fixture read failed: {warm}");
    let registration = &f.registrations[0];
    let collection = airk_store::service::collection::Collection::existing(
        Path::new(&registration.data_root),
        &registration.root,
        &registration.collection,
    )?;
    let store = collection.selected_store()?;
    let directory = store.directory();
    let gate = directory
        .parent()
        .context("incarnation parent missing")?
        .parent()
        .context("collection parent missing")?
        .join(".current-gates")
        .join(directory.file_name().context("incarnation missing")?);
    let held = hold_current_gate(&gate)?;
    // native read: each held-gate rejection must execute exactly once to retain
    // its actual phase; the retry helper is the behavior under examination.
    let native = tokio::time::timeout(
        Duration::from_secs(15),
        backend.call(
            "airk_read_file".into(),
            arguments.as_object().unwrap().clone(),
        ),
    )
    .await??;
    // The public MCP catalog excludes arbitrary indexed line ranges. Keep
    // the wire refusal and send the equivalent one-index owner read through
    // the pipe, once, with the gate still held.
    let open = super::open_read_support::open_arguments(&arguments)?;
    let wire = mcp.transport.request_until(
        2,
        "tools/call",
        json!({"name":"read_indexed_range","arguments":open}),
        Instant::now() + Duration::from_secs(20),
    )?;
    let mut piped_arguments = open
        .as_object()
        .context("object arguments required")?
        .clone();
    piped_arguments.remove("index_ids");
    let piped = tokio::time::timeout(
        Duration::from_secs(20),
        crate::common::registry::request(
            &f.control,
            ControlMethod::ToolsCall {
                tool: "read_indexed_range".into(),
                arguments: piped_arguments.clone(),
                selection: http::Scope::indexes([f.indexes[0]]).open_selection(),
                response_mode: airk_core::service::ToolResponseMode::Full,
                usage_client: airk_core::usage::ClientFamily::Unknown,
                read_attempt: None,
            },
        ),
    )
    .await??;
    let ControlResponse::ToolResult { result: piped } = piped else {
        anyhow::bail!(
            "busy open pipe read gave no result: {}",
            serde_json::to_string(&piped)?
        );
    };
    ensure!(wire.get("error").is_none(), "busy MCP RPC error: {wire}");
    assert_eq!(wire["result"]["isError"], true, "{wire}");
    assert_eq!(
        body(&wire["result"])?["error"]["code"],
        "UNKNOWN_TOOL",
        "{wire}"
    );
    // The open read of one folder has no combined receipt. It reaches the held
    // member and says that the same request may be repeated.
    assert_eq!(piped["isError"], true, "busy open read: {piped}");
    let busy = body(&piped)?;
    assert_eq!(busy["status"], "retry", "{busy}");
    assert_eq!(busy["code"], "publication_busy", "{busy}");
    assert_eq!(busy["action"], "repeat_same_request", "{busy}");
    assert_eq!(busy["retryable"], true, "{busy}");
    assert!(
        busy["retry_after_ms"]
            .as_u64()
            .is_some_and(|delay| (1..=1000).contains(&delay)),
        "{busy}"
    );
    let members = &busy["scope_observation"]["members"];
    assert_eq!(members.as_array().map(Vec::len), Some(1), "{busy}");
    assert_eq!(members[0]["index_id"], json!(f.indexes[0]), "{busy}");
    assert!(busy.get("read_retry").is_none(), "{busy}");
    assert!(airk_core::combined_reads::read_retry::validated_retry(&busy).is_none());
    let retry = read_retry::classify(&piped).context("the open retry was not recognized")?;
    assert!(retry.publication && !retry.fresh_brokerage, "{retry:?}");
    assert_eq!(native["isError"], true, "{native}");
    let canonical = body(&native)?;
    let untouched = canonical.clone();
    let retry = airk_core::combined_reads::read_retry::validated_retry(&canonical)
        .with_context(|| format!("exact single-member retry metadata absent: {canonical}"))?;
    assert_eq!(
        canonical, untouched,
        "retry validation changed the original failure"
    );
    assert_eq!(retry.index_id, f.indexes[0]);
    assert_eq!(
        canonical["selection"]["identity"],
        json!(retry.selection_identity)
    );
    assert_eq!(canonical["error"]["code"], "member_unavailable");
    assert_eq!(canonical["error"]["retryable"], false);
    let original = canonical
        .pointer(&retry.result_pointer)
        .context("original retry basis missing")?;
    assert_eq!(
        original
            .get("code")
            .or_else(|| original.get("error").and_then(|value| value.get("code"))),
        Some(&json!(retry.code))
    );
    let mut forged = canonical.clone();
    forged["read_retry"]["selection_identity"] = json!("ff".repeat(32));
    assert!(airk_core::combined_reads::read_retry::validated_retry(&forged).is_none());
    drop(held);
    let recovered = native_read(backend.as_ref(), "airk_read_file", &arguments).await?;
    assert_ne!(
        recovered["isError"], true,
        "read did not recover after exact gate release: {recovered}"
    );
    // The unchanged open request is answered too, once the gate is free.
    let reopened = pipe_read(
        &f,
        http::Scope::indexes([f.indexes[0]]).open_selection(),
        "read_indexed_range",
        &Value::Object(piped_arguments),
    )
    .await?
    .map_err(|refused| anyhow::anyhow!("open read stayed refused: {refused}"))?;
    assert_ne!(reopened["isError"], true, "{reopened}");
    backend.close();
    backend.shutdown().await?;
    f.assert_sources_unchanged()?;
    Ok(())
}
