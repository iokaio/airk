// SPDX-License-Identifier: Apache-2.0
//! Retained hook evidence over the native owner pipe, CLI, I2, I3, and MCP.

use super::super::*;
use crate::surface_closure::browser_read;
use airk_core::{
    agent_assist::{
        hook::{HOOK_SCHEMA, HookClient, HookEvent, HookEventKind, ToolKind},
        receipt::{BashHookCapture, CaptureState, Termination, parse_bash_hook_capture},
    },
    service::{ToolResponseMode, ToolSelection},
    usage::ClientFamily,
    workbench_records::{Capture, Client, RecordClass, RetentionMode, WorkbenchId},
};
use airk_service::workbench_records::{
    ClassPolicy, WriteResult, bind,
    binding::{HookParticipant, ReceiptFence, Registry, TurnBinding, qualify_legacy_receipt},
};

#[tokio::test]
async fn recording_retains_failed_console_witness_across_real_transports() -> Result<()> {
    let mut fixture = Fixture::with_runtime_topology(true, 3, false, None, false, false, true)?;
    let parent = fixture.owner.path().canonicalize()?;
    // The paired image is present for I4 identity only. Hook callbacks below
    // run the actual CLI parser without consulting the user's installation.
    let mut isolated = common::i4_fixture::I4Fixture::prepare(&parent, &std::env::current_exe()?)?;
    isolated.set_source_git_owner(fixture.owner.path());
    seed_recording_catalog(&fixture, &isolated)?;
    fixture.control = isolated.control.clone();
    let service = tokio::task::spawn_blocking(move || isolated.start()).await??;
    assert_capture_only_callbacks(&fixture, &parent)?;
    let index = fixture.indexes[2];
    let project = fixture.projects[2];
    let clock = pipe::clock(&fixture.control).await?;
    let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
        "index_ids":[index],"project_ids":[project]});
    let id = |byte| -> WorkbenchId { Incarnation::from_bytes([byte; 16]).try_into().unwrap() };
    let instance = Incarnation::from_bytes([90; 16]);
    let registry = Registry::new(instance, &fixture.control)?;
    let cwd = Path::new(&fixture.registrations[2].root).canonicalize()?;
    let turn = registry.register_fixture(
        TurnBinding {
            service_instance: instance,
            owner: Incarnation::from_bytes([91; 16]),
            conversation: id(92),
            click: id(93),
            process_owner: Incarnation::from_bytes([94; 16]),
            scope: Sha256Digest::from_bytes([95; 32]),
            index,
            roots: [SourceRootId::from_identity(Incarnation::from_bytes(
                [52; 16],
            ))]
            .into(),
            other_indexes: Default::default(),
            write_folder_outside_project: false,
            write_root: None,
            cwd: cwd.clone(),
            client: Client::ClaudeCode,
            expected_vendor_session: Some("console-fixture".into()),
        },
        || true,
    )?;
    registry.bind_vendor(turn, "console-fixture")?;
    // A parsed failing suite with a text canary from the console, not a saved trail row.
    let evidence = parse_bash_hook_capture(BashHookCapture {
        argv: &["cargo", "test", "--lib"],
        session_id: "console-fixture",
        tool_use_id: "failing-cargo-suite",
        termination: Termination::Exit { code: 101 },
        capture: CaptureState::Unknown,
        merged_output: "    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.01s\n     Running unittests src/lib.rs (target/debug/deps/example-01abcdef01abcdef.exe)\n\nrunning 1 test\ntest cases::fails ... FAILED\n\nfailures:\n\n---- cases::fails stdout ----\nPRIVATE_CONSOLE_FIXTURE\n\nfailures:\n    cases::fails\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out\n\nerror: test failed, to rerun pass `--lib`\n",
    });
    let input = HookEvent {
        schema: HOOK_SCHEMA.into(),
        client: HookClient::ClaudeCode,
        session: "console-fixture".into(),
        agent: None,
        cwd: cwd.to_string_lossy().into(),
        event: HookEventKind::PostToolUse {
            tool: ToolKind::Other,
            paths: vec![],
        },
        observations: Vec::new(),
        tool_evidence: None,
        failure_link: None,
        command_result: Some(evidence.into()),
        profile: None,
    };
    let qualified = qualify_legacy_receipt(&input, ReceiptFence::Instance, true, true)
        .map_err(|code| anyhow::anyhow!("{code}"))?
        .context("fixture receipt was not qualified")?
        .for_recording()
        .context("fixture receipt cwd was not resolved")?;
    let participant = HookParticipant {
        child: None,
        client: HookClient::ClaudeCode,
        vendor_session: input.session.clone(),
        vendor_child: None,
    };
    assert!(matches!(
        registry.append_hook_receipt(turn, &participant, &qualified, 1, None)?,
        Some(WriteResult::Accepted(_))
    ));

    let query = json!({"session":turn.session(),"capture":"outline"});
    let native = airk_cli::service_runtime::request(
        &fixture.control,
        ControlMethod::ToolsCall {
            tool: "trail_query".into(),
            arguments: query.as_object().unwrap().clone(),
            selection: ToolSelection::Open {
                index_ids: vec![index.to_string()],
                index_set_ids: vec![],
                workspace: None,
            },
            response_mode: ToolResponseMode::Full,
            usage_client: ClientFamily::Cli,
            read_attempt: None,
        },
    )
    .await?;
    let ControlResponse::ToolResult { result } = native else {
        anyhow::bail!("native trail refused: {}", serde_json::to_string(&native)?);
    };
    let retained = body(&result)?;
    let observed = &retained["result"]["events"][0]["row"];
    assert_eq!(observed["status"], "observed");
    assert_eq!(observed["witness"]["kind"], "typed_receipt");
    assert_eq!(observed["event"]["kind"], "test_receipt");
    assert_eq!(observed["event"]["runner"], "cargo");
    assert_eq!(observed["event"]["failing_names"], json!(["cases::fails"]));
    assert_eq!(
        observed["event"]["counts"],
        json!({"passed":0,"failed":1,"ignored":0})
    );
    assert!(!retained.to_string().contains("PRIVATE_CONSOLE_FIXTURE"));

    let mut editor = AgentParitySession::start(&fixture)?;
    let admitted = editor.call(json!({"scope_select":{"selection":selection}}))?;
    assert_eq!(admitted["status"], "scope", "{admitted}");
    let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes([index]))?;
    let arguments = query.to_string();
    let (code, stdout, stderr) = airkctl_full(
        &fixture,
        &[
            "tools",
            "call",
            "trail_query",
            "--index",
            &index.to_string(),
            "--output",
            "json",
            "--args",
            &arguments,
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(body(&serde_json::from_str(&stdout)?)?, retained);
    assert_eq!(
        workbench_session(&mut editor, "trail_query", &query)?,
        retained
    );
    let endpoint = mcp.transport.endpoint.clone();
    assert_eq!(
        browser_read(
            &fixture,
            &endpoint,
            project,
            &selection,
            "trail_query",
            &query
        )
        .await?,
        retained
    );
    assert_eq!(workbench_mcp(&mut mcp, 2, "trail_query", &query)?, retained);

    // A plausible recording address is never a grant to the observed row.
    let forged = json!({"session": id(211), "capture":"outline"});
    let refused = browser_read(
        &fixture,
        &endpoint,
        project,
        &selection,
        "trail_query",
        &forged,
    )
    .await?;
    assert!(
        refused["result"]["events"]
            .as_array()
            .is_some_and(Vec::is_empty)
    );
    assert_ne!(refused["result"]["status"], "found");
    assert!(!refused.to_string().contains("cases::fails"));
    assert_eq!(
        workbench_session(&mut editor, "trail_query", &forged)?,
        refused
    );
    let (code, stdout, stderr) = airkctl_full(
        &fixture,
        &[
            "tools",
            "call",
            "trail_query",
            "--index",
            &index.to_string(),
            "--output",
            "json",
            "--args",
            &forged.to_string(),
        ],
    )
    .await?;
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(body(&serde_json::from_str(&stdout)?)?, refused);

    bind(&fixture.control)?.set_policy(
        RecordClass::Activity,
        ClassPolicy {
            enabled: false,
            retention: RetentionMode::Days90,
            capture: Some(Capture::Outline),
        },
    )?;
    assert!(matches!(
        registry.append_hook_receipt(turn, &participant, &qualified, 2, None)?,
        Some(WriteResult::RecordingOff)
    ));
    let off = workbench_session(&mut editor, "trail_query", &query)?;
    assert_eq!(off["result"]["recording"], "off");
    assert_eq!(off["result"]["events"], retained["result"]["events"]);
    assert_eq!(
        browser_read(
            &fixture,
            &endpoint,
            project,
            &selection,
            "trail_query",
            &query
        )
        .await?,
        off
    );

    let restricted = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
        "index_ids":[fixture.indexes[0]],"project_ids":[fixture.projects[0]]});
    // A private prefix grant needs a retained MCP witness to disclose a session.
    let withheld = browser_read(
        &fixture,
        &endpoint,
        fixture.projects[0],
        &restricted,
        "trail_query",
        &query,
    )
    .await?;
    assert_eq!(withheld["schema"], "airk.workbench.trail-query/1");
    let page = &withheld["result"];
    assert_eq!(page["status"], "no_session");
    assert_eq!(page["session_id"], Value::Null);
    assert_eq!(page["events"], json!([]));
    assert_eq!(page["next_cursor"], Value::Null);
    drop(editor);
    drop(mcp);
    // The registry retains the protected state directory handle on Windows.
    drop(registry);
    tokio::task::spawn_blocking(move || service.shutdown())
        .await?
        .context("settled I4 service shutdown and fixture cleanup")?;
    Ok(())
}

fn seed_recording_catalog(
    fixture: &Fixture,
    isolated: &common::i4_fixture::I4Fixture,
) -> Result<()> {
    let control = &isolated.control;
    drop(ServiceRegistry::open(
        control,
        Incarnation::from_bytes([110; 16]),
    )?);
    settle_genesis(
        control,
        airk_cli::runtime_pair::engine_identity_at(&isolated.airk)?,
    )?;

    // The I4 root owns its namespace and readiness files. Move only the
    // independent catalog rows from the already settled source fixture.
    let database = "service-1.4.sqlite3";
    let connection = Connection::open(control.join(database))?;
    connection.execute(
        "ATTACH DATABASE ?1 AS seed",
        [fixture
            .control
            .join(database)
            .to_str()
            .context("catalog seed path")?],
    )?;
    let tx = connection.unchecked_transaction()?;
    tx.execute_batch(
        "INSERT INTO projects SELECT * FROM seed.projects;
         INSERT INTO index_definitions SELECT * FROM seed.index_definitions;
         INSERT INTO index_sources SELECT * FROM seed.index_sources;
         INSERT INTO query_projects SELECT * FROM seed.query_projects;
         INSERT INTO project_index_memberships SELECT * FROM seed.project_index_memberships;
         INSERT INTO project_index_scopes SELECT * FROM seed.project_index_scopes;",
    )?;
    tx.commit()?;
    connection.execute_batch("DETACH DATABASE seed;")?;
    drop(connection);
    ServiceRegistry::open_saved(control)?
        .catalog_state()?
        .context("I4 catalog was not activated")?;
    Ok(())
}

fn assert_capture_only_callbacks(fixture: &Fixture, parent: &Path) -> Result<()> {
    let cases = [
        ("claude-code", None),
        ("codex", None),
        ("copilot", Some("sessionStart")),
    ];
    for (client, event) in cases {
        let profile = parent.join(client);
        fs::create_dir(&profile)?;
        let input = if event.is_some() {
            json!({"sessionId":"unbound-capture-fixture","cwd":profile,"source":"new"})
        } else {
            json!({"session_id":"unbound-capture-fixture","cwd":profile,"hook_event_name":"SessionStart","source":"startup"})
        };
        let mut adapter = Ctl::new();
        adapter
            .without_installation()
            .arg("--service-runtime-dir")
            .arg(&fixture.control);
        adapter
            .args(["hook", client])
            .args(event)
            .input(serde_json::to_vec(&input)?);
        let output = adapter.output_until(Instant::now() + Duration::from_secs(3))?;
        assert!(
            output.status.success() && output.stdout.is_empty() && output.stderr.is_empty(),
            "{output:?}"
        );
    }
    for name in [
        "agent-sessions.json",
        "agent-trace.jsonl",
        "workbench-records",
    ] {
        assert!(
            !fixture.control.join(name).exists(),
            "unbound hooks created {name}"
        );
    }
    Ok(())
}
