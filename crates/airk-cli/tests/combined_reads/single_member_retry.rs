// SPDX-License-Identifier: Apache-2.0
//! Actual native and CLI retry refusals, with the public MCP admission boundary.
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
async fn single_required_member_busy_read_keeps_exact_retry_basis_through_native_cli_and_mcp()
-> Result<()> {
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
    let mut command = Ctl::new();
    command
        .window(f.session_window().await?)
        .arg("--service-runtime-dir")
        .arg(&f.control)
        .args(["tools", "call", "airk_read_file", "--args"])
        .arg(arguments.to_string());
    // native read: one deliberate negative CLI observation, never a replay loop.
    let cli = tokio::task::spawn_blocking(move || {
        read_retry::once_until(&command, Instant::now() + Duration::from_secs(15))
    })
    .await??;
    ensure!(
        cli.status.code() == Some(1),
        "blocked CLI unexpectedly succeeded: {cli:?}"
    );
    let cli: Value = serde_json::from_slice(&cli.stdout)?;
    // The public MCP catalog excludes arbitrary indexed line ranges. Keep
    // the wire refusal and compare the equivalent one-index operator reads
    // through CLI and the pipe, once each with the gate still held.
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
        airk_cli::service_runtime::request(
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
    let mut command = Ctl::new();
    command
        .with_fixture_discovery(f.discovery())
        .arg("--service-runtime-dir")
        .arg(&f.control)
        .args(["tools", "call", "read_indexed_range", "--index"])
        .arg(f.indexes[0].to_string())
        .arg("--args")
        .arg(serde_json::to_string(&piped_arguments)?);
    let open_cli = tokio::task::spawn_blocking(move || {
        read_retry::once_until(&command, Instant::now() + Duration::from_secs(20))
    })
    .await??;
    assert_eq!(open_cli.status.code(), Some(1), "{open_cli:?}");
    let open_cli: Value = serde_json::from_slice(&open_cli.stdout)?;
    for (route, envelope) in [("open CLI", &open_cli), ("open pipe", &piped)] {
        assert_eq!(
            envelope["isError"], true,
            "{route}: busy open read: {envelope}"
        );
    }
    // The same exact retry basis, as far as the one-index read reports one.
    assert_eq!(
        read_retry::classify(&open_cli),
        read_retry::classify(&piped),
        "busy open read retry basis differs: CLI={open_cli}; pipe={piped}"
    );
    assert_parity(
        "busy one-index open read CLI vs pipe",
        &body(&piped)?,
        &body(&open_cli)?,
    )?;
    for (route, envelope) in [("native", &native), ("CLI", &cli)] {
        assert_eq!(envelope["isError"], true, "{route}: {envelope}");
        let canonical = body(envelope)?;
        let untouched = canonical.clone();
        let retry = airk_core::combined_reads::read_retry::validated_retry(&canonical)
            .with_context(|| {
                format!("{route}: exact single-member retry metadata absent: {canonical}")
            })?;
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
    }
    drop(held);
    let recovered = native_read(backend.as_ref(), "airk_read_file", &arguments).await?;
    assert_ne!(
        recovered["isError"], true,
        "read did not recover after exact gate release: {recovered}"
    );
    backend.close();
    backend.shutdown().await?;
    f.assert_sources_unchanged()?;
    Ok(())
}
