// SPDX-License-Identifier: Apache-2.0
//! Real I3 Browser and I2 WindowScope journeys with a deterministic vendor subprocess.
use super::super::{
    AgentParitySession, Fixture, OwnedProcess, fixture_child_command, http, pipe, workbench_session,
};
use airk_core::{identity::Incarnation, service::WindowScopeSelection};
use anyhow::{Context, Result, ensure};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::{Request, client::conn::http1};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const OWNER_TEST: &str = "workbench::host::tests::scope_owner_subprocess";

pub(super) fn fixture_command() -> Result<Command> {
    let image = std::env::var_os("AIRK_TEST_WB_SCOPE_HOST_IMAGE")
        .map(PathBuf::from)
        .context("set AIRK_TEST_WB_SCOPE_HOST_IMAGE to the matching airk library test image")?;
    Ok(fixture_command_for(&image))
}

pub(super) fn fixture_command_for(image: &Path) -> Command {
    let mut command = fixture_child_command(image);
    command
        .args(["--ignored", "--exact", OWNER_TEST, "--nocapture"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(0x08000000);
    command
}

fn id(byte: u8) -> Incarnation {
    Incarnation::from_bytes([byte; 16])
}

fn prepare(conversation: Incarnation, scope: &Value, folder: &Path) -> Value {
    json!({
        "conversation_id":conversation,
        "draft":{
            "revision":id(89),"read_scope_id":scope["selection"]["scope_identity"],
            "destination":"local deterministic fixture","prompt":"Check the isolated fixture.",
            "history":[],"skill":null,"context_enabled":false,"attachment_budget_bytes":null,"evidence":[]
        },
        "viewed_revision":id(89),"adapter_id":"claude","working_directory":folder,
        "history":{"kind":"fresh"},"turn_kind":"work","edit_mode":"ask_before_editing"
    })
}

fn receipt(turn: &Value, folder: &Path, conversation: Incarnation, scope: &Value) -> Result<Value> {
    let receipt = &turn["turn"]["receipt"];
    assert!(
        matches!(
            turn["turn"]["phase"].as_str(),
            Some("admitted" | "acknowledged" | "streaming")
        ),
        "{turn}"
    );
    assert_eq!(receipt["conversation_id"], json!(conversation));
    assert_eq!(
        receipt["read_scope_id"],
        scope["selection"]["scope_identity"]
    );
    assert_eq!(
        receipt["intended_write_folder"],
        json!(folder.canonicalize()?)
    );
    assert_eq!(receipt["history"], json!({"kind":"fresh"}));
    Ok(receipt.clone())
}

struct Browser {
    port: u16,
    token: String,
    project: airk_core::index_catalog::QueryProjectId,
}

impl Browser {
    async fn call(&self, operation: &str, input: Value) -> Result<(u16, Value)> {
        let host = format!("127.0.0.1:{}", self.port);
        let socket =
            tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, self.port)).await?;
        let (mut client, connection) = http1::handshake(TokioIo::new(socket)).await?;
        let driver = tokio::spawn(connection);
        let req = Request::post(format!(
            "/admin/api/v1/spaces/{}/call/{operation}",
            self.project
        ))
        .header("host", &host)
        .header("origin", format!("http://{host}"))
        .header("authorization", format!("Bearer {}", self.token))
        .header("sec-fetch-site", "same-origin")
        .header("x-airk-request", "1")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(input.to_string())))?;
        let reply = client.send_request(req).await?;
        let status = reply.status().as_u16();
        let body = serde_json::from_slice(&reply.into_body().collect().await?.to_bytes())?;
        drop(client);
        driver.await??;
        Ok((status, body))
    }

    async fn ok(&self, operation: &str, input: Value) -> Result<Value> {
        let (status, reply) = self.call(operation, input).await?;
        ensure!(status == 200, "{operation}: {reply}");
        Ok(reply["result"].clone())
    }

    async fn live_turn(&self, address: &Value) -> Result<Value> {
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                let turn = self.ok("workbench.turn.read", address.clone()).await?;
                ensure!(
                    turn["turn"]["phase"] != "terminal",
                    "fixture child exited before its cwd observation: {turn}"
                );
                if turn["events"].to_string().contains("fixture cwd verified") {
                    return Ok(turn);
                }
            }
        })
        .await?
    }

    async fn preview_turn(
        &self,
        selection: &WindowScopeSelection,
        scope: &Value,
        folder: &Path,
        conversation: Incarnation,
    ) -> Result<Value> {
        let mut draft = prepare(conversation, scope, folder);
        draft["selection"] = json!(selection);
        draft["draft"]["context_enabled"] = json!(true);
        draft["draft"]["evidence"] = json!([{
            "id":id(90),
            "origin":{"screen_context":{"operation":"review_changes","read_scope_id":scope["selection"]["scope_identity"]}},
            "lines":null,"original_text":"café <source>","edit":"original","removed":false,"pinned":false
        }]);
        let preview = self.ok("workbench.prepare_turn", draft).await?;
        assert_eq!(preview["outcome"]["status"], "ready", "{preview}");
        assert_eq!(
            preview["binding"]["intended_write_folder"],
            json!(folder.canonicalize()?)
        );
        Ok(preview)
    }

    async fn start_turn(
        &self,
        selection: &WindowScopeSelection,
        scope: &Value,
        folder: &Path,
        conversation: Incarnation,
    ) -> Result<Value> {
        let preview = self
            .preview_turn(selection, scope, folder, conversation)
            .await?;
        let address = json!({
            "owner_generation":preview["owner_generation"], "conversation_id":conversation, "click_id":preview["click_id"]
        });
        let confirmed = self
            .ok(
                "workbench.admission.claim",
                json!({"conversation_id":conversation,"click_id":preview["click_id"]}),
            )
            .await?;
        assert_eq!(confirmed["status"], "turn", "{confirmed}");
        let attachment = preview["outcome"]["attachment_utf8"]
            .as_str()
            .context("missing frozen browser attachment")?;
        assert!(attachment.contains("café <source>"));
        let receipt = &self.ok("workbench.turn.read", address.clone()).await?["turn"]["receipt"];
        let digest = format!("{:x}", Sha256::digest(attachment.as_bytes()));
        assert_eq!(
            preview["outcome"]["receipt"]["attachment_bytes"],
            attachment.len()
        );
        assert_eq!(preview["outcome"]["receipt"]["packet_sha256"], digest);
        assert_eq!(receipt["packet_sha256"], digest);
        Ok(address)
    }
}

fn editor_scope(
    session: &mut AgentParitySession,
    selection: &WindowScopeSelection,
) -> Result<Value> {
    let granted = session.call(json!({"scope_select":{"selection":selection}}))?;
    assert_eq!(granted["status"], "scope", "{granted}");
    let arguments = json!({"index_ids":selection.index_ids,"project_ids":selection.project_ids,
        "limit_per_index":8,"max_bytes":8192,"verification":"off","member_availability":"report"});
    let read = workbench_session(session, "airk_list_files", &arguments)?;
    let scope = read["selection"].clone();
    assert_eq!(scope["selection"]["owner"], "window");
    assert_eq!(
        scope["selection"]["scope_identity"],
        granted["scope_identity"]
    );
    Ok(scope)
}

fn editor_preview(
    session: &mut AgentParitySession,
    scope: &Value,
    folder: &Path,
    conversation: Incarnation,
) -> Result<Value> {
    let mut draft = prepare(conversation, scope, folder);
    draft["captured_scope"] = scope.clone();
    let preview = session.call(json!({"prepare_turn":draft}))?;
    assert_eq!(preview["status"], "turn_prepared", "{preview}");
    assert_eq!(preview["result"]["outcome"]["status"], "ready", "{preview}");
    assert_eq!(
        preview["binding"]["intended_write_folder"],
        json!(folder.canonicalize()?)
    );
    Ok(preview)
}

fn editor_claim(
    preview: &Value,
    scope: &Value,
    conversation: Incarnation,
    click: Incarnation,
) -> Value {
    json!({"workbench_admission_claim":{"prepared":{
        "conversation_id":conversation,"click_id":click,"current_scope":scope,
        "packet_id":preview["result"]["outcome"]["request"]["packet_id"],
        "preview_binding":preview["preview_binding"],
    }}})
}

fn editor_start(
    session: &mut AgentParitySession,
    scope: &Value,
    folder: &Path,
    conversation: Incarnation,
    click: Incarnation,
) -> Result<()> {
    let preview = editor_preview(session, scope, folder, conversation)?;
    let packet = &preview["result"]["outcome"]["request"];
    let claim = session.call(editor_claim(&preview, scope, conversation, click))?;
    assert_eq!(claim["status"], "workbench_admission_held", "{claim}");
    let sent = session.call(editor_send(packet, conversation, click))?;
    assert_eq!(sent["status"], "turn", "{sent}");
    assert_eq!(sent["turn"]["receipt"]["packet_id"], packet["packet_id"]);
    assert_eq!(
        sent["turn"]["receipt"]["packet_sha256"],
        packet["packet_sha256"]
    );
    Ok(())
}

fn editor_send(packet: &Value, conversation: Incarnation, click: Incarnation) -> Value {
    json!({"send":{
        "conversation_id":conversation,"click_id":click,"packet":packet,"adapter_id":"claude",
        "history":{"kind":"fresh"},"turn_kind":"work","edit_mode":"ask_before_editing","allow_subagents":false
    }})
}

fn editor_live_turn(session: &mut AgentParitySession, address: &Value) -> Result<Value> {
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        let turn = session.call(json!({"read":address}))?;
        ensure!(
            turn["turn"]["phase"] != "terminal",
            "fixture child exited before its cwd observation: {turn}"
        );
        if turn["events"].to_string().contains("fixture cwd verified") {
            return Ok(turn);
        }
        ensure!(
            Instant::now() < until,
            "fixture child cwd observation timed out: {turn}"
        );
    }
}

#[tokio::test]
#[ignore = "requires the matched AIRK_TEST_WB_SCOPE_HOST_IMAGE airk library test image"]
async fn scope_management_read_changes_keep_live_browser_and_editor_write_bindings() -> Result<()> {
    use rusqlite::{Connection, params};

    let f = Fixture::new(false)?;
    let project = f.projects[0];
    let indexes = [f.indexes[0], f.indexes[2]];
    let first_folder = Path::new(&f.registrations[0].root).join("api");
    let second_folder = Path::new(&f.registrations[2].root).join("api");
    {
        let db = Connection::open(f.control.join("service-1.4.sqlite3"))?;
        let index = indexes[1].to_string();
        let project = project.to_string();
        db.execute(
            "INSERT INTO project_index_memberships VALUES(?1,?2,1)",
            params![project, index],
        )?;
        assert_eq!(db.execute(
            "INSERT INTO project_index_scopes SELECT ?1,index_id,id,'subtree','api' FROM index_sources WHERE index_id=?2",
            params![project, index],
        )?, 1);
    }

    let _service = f.start().await?;
    let clock = pipe::clock(&f.control).await?;
    let select = |index_ids: Vec<_>| WindowScopeSelection {
        namespace: clock.namespace,
        expected_catalog_revision: clock.revision,
        index_ids,
        project_ids: vec![project],
    };
    let wide = select(indexes.into());
    let narrow = select(vec![indexes[1]]);
    let listener = http::HttpMcpSession::start(&f.control, http::Scope::none())?;
    let browser = Browser {
        port: listener.endpoint.url.port(),
        token: airk_ipc::http_access::load(&f.control, &listener.endpoint)?,
        project,
    };
    let claim_barrier = f.owner.path().join("browser-claim");
    std::fs::create_dir(&claim_barrier)?;
    let mut command = fixture_command()?;
    command
        .env("AIRK_TEST_WB_CLAIM_BARRIER", &claim_barrier)
        .env("AIRK_TEST_SCOPE_BROWSER_CONTROL", &f.control)
        .env("AIRK_TEST_SCOPE_BROWSER_PROJECT", project.to_string())
        .env("AIRK_TEST_SCOPE_BROWSER_FOLDER", &first_folder);
    let mut helper = OwnedProcess::start_with_process_limit(command, 5)?;
    let stderr = helper
        .child
        .stderr
        .take()
        .context("helper readiness stream")?;
    let ready = tokio::task::spawn_blocking(move || -> Result<_> {
        let mut stderr = BufReader::new(stderr);
        let mut line = String::new();
        ensure!(
            stderr.read_line(&mut line)? > 0 && line.trim_end() == "scope-browser-helper-ready",
            "browser helper did not complete its owner handshake"
        );
        Ok(stderr)
    });
    let _readiness = tokio::time::timeout(Duration::from_secs(8), ready).await???;
    let browser_scope = browser.ok("workbench.scope", json!(wide)).await?;
    assert_eq!(browser_scope["selection"]["owner"], "admin");
    let first = browser
        .start_turn(&wide, &browser_scope, &first_folder, id(31))
        .await?;
    let initial = browser.live_turn(&first).await?;
    let original = receipt(&initial, &first_folder, id(31), &browser_scope)?;
    let new_scope = browser.ok("workbench.scope", json!(narrow)).await?;
    assert_ne!(
        new_scope["selection"]["scope_identity"],
        browser_scope["selection"]["scope_identity"]
    );
    let mut crossed = prepare(id(32), &new_scope, &first_folder);
    crossed["selection"] = json!(narrow);
    let (status, refused) = browser.call("workbench.prepare_turn", crossed).await?;
    assert!(status >= 400, "{refused}");
    assert_eq!(
        refused["error"]["code"],
        "workbench_packet_binding_mismatch"
    );
    let retained = browser.ok("workbench.turn.read", first.clone()).await?;
    assert_eq!(
        receipt(&retained, &first_folder, id(31), &browser_scope)?,
        original
    );
    let second = browser
        .start_turn(&narrow, &new_scope, &second_folder, id(33))
        .await?;
    receipt(
        &browser.live_turn(&second).await?,
        &second_folder,
        id(33),
        &new_scope,
    )?;
    assert_eq!(
        browser.ok("workbench.turn.read", first.clone()).await?["turn"]["receipt"],
        original
    );
    browser.ok("workbench.turn.stop", first).await?;
    browser.ok("workbench.turn.stop", second).await?;
    // Every replacement drops an installed selection on the same workers.
    for _ in 0..85 {
        browser
            .preview_turn(&wide, &browser_scope, &first_folder, id(41))
            .await?;
    }

    let owner = fixture_command()?.spawn()?;
    let mut editor = AgentParitySession::spawn(&f.control, true, |reader, server, options| {
        airkctl::cli::session::serve_scope_fixture(reader, server, options, owner)
    })?;
    let first_scope = editor_scope(&mut editor, &wide)?;
    let hello = editor.call(json!({"hello":{"protocol":1,"owner_kind":"vscode_panel"}}))?;
    assert_eq!(hello["status"], "hello", "{hello}");
    editor_start(&mut editor, &first_scope, &first_folder, id(34), id(35))?;
    let first_address = json!({"conversation_id":id(34),"click_id":id(35)});
    let first = editor_live_turn(&mut editor, &first_address)?;
    let original = receipt(&first, &first_folder, id(34), &first_scope)?;
    let current_scope = editor_scope(&mut editor, &narrow)?;
    assert_ne!(
        first_scope["selection"]["scope_identity"],
        current_scope["selection"]["scope_identity"]
    );
    let read = editor.call(json!({"read":first_address}))?;
    assert_eq!(
        receipt(&read, &first_folder, id(34), &first_scope)?,
        original
    );
    assert_eq!(
        editor.call(json!({"scope_release":{}}))?["status"],
        "scope_released"
    );
    let read = editor.call(json!({"read":first_address}))?;
    assert_eq!(
        receipt(&read, &first_folder, id(34), &first_scope)?,
        original
    );
    let fresh_scope = editor_scope(&mut editor, &narrow)?;
    editor_start(&mut editor, &fresh_scope, &second_folder, id(36), id(37))?;
    let fresh_address = json!({"conversation_id":id(36),"click_id":id(37)});
    let fresh = editor_live_turn(&mut editor, &fresh_address)?;
    receipt(&fresh, &second_folder, id(36), &fresh_scope)?;
    assert_eq!(
        editor.call(json!({"read":first_address}))?["turn"]["receipt"],
        original
    );
    editor.call(json!({"stop":first_address}))?;
    editor.call(json!({"stop":{"conversation_id":id(36),"click_id":id(37)}}))?;
    let scope = editor_scope(&mut editor, &wide)?;
    let arguments = json!({"index_ids":wide.index_ids,"project_ids":wide.project_ids,
        "limit_per_index":2,"max_bytes":8192,"verification":"off","member_availability":"report"});
    let before = workbench_session(&mut editor, "airk_list_files", &arguments)?;
    let browser_preview = browser
        .preview_turn(&wide, &browser_scope, &first_folder, id(38))
        .await?;
    let before_claim = browser
        .preview_turn(&wide, &browser_scope, &first_folder, id(42))
        .await?;
    let editor_early = editor_preview(&mut editor, &scope, &first_folder, id(43))?;

    let member = before["publication_vector"]["members"]
        .as_array()
        .context("members")?
        .iter()
        .find(|member| member["index_id"] == json!(indexes[1]))
        .context("fixture member")?;
    let selected_text = "Retained café excerpt from policy.md.";
    let evidence = json!({
        "id":id(91),
        "origin":{
            "index_id":indexes[1],
            "project_ids":[project],
            "source_root_id":airk_core::index_catalog::SourceRootId::from_identity(id(52)),
            "source_relative_path":"api/policy.md",
            "publication":member["publication"],
        },
        "lines":null,"original_text":selected_text,"edit":"original","removed":false,"pinned":false
    });
    let draft_with_evidence = |conversation, observation: &Value| {
        let mut input = prepare(conversation, observation, &first_folder);
        input["draft"]["context_enabled"] = json!(true);
        input["draft"]["attachment_budget_bytes"] = json!(4096);
        input["draft"]["evidence"] = json!([evidence]);
        input
    };
    let mut browser_refresh = draft_with_evidence(id(45), &browser_scope);
    browser_refresh["selection"] = json!(wide);
    let mut editor_refresh = draft_with_evidence(id(46), &scope);
    editor_refresh["captured_scope"] = scope.clone();
    let old_browser = browser
        .ok("workbench.prepare_turn", browser_refresh.clone())
        .await?;
    let old_editor = editor.call(json!({"prepare_turn":editor_refresh}))?;
    assert_eq!(old_browser["outcome"]["status"], "ready", "{old_browser}");
    assert_eq!(
        old_editor["result"]["outcome"]["status"], "ready",
        "{old_editor}"
    );
    assert!(old_browser.get("evidence_warnings").is_none());
    assert!(old_editor.get("evidence_warnings").is_none());

    let path = second_folder.join("policy.md");
    let original = std::fs::read(&path)?;
    let mut changed = original.clone();
    changed.extend_from_slice(b"\nNew member publication for the Send fence.\n");
    let project_binding = f.registrations[2].binding;
    let response = airk_cli::service_runtime::request(
        &f.control,
        airk_core::service::ControlMethod::Pause {
            project: project_binding,
            paused: false,
        },
    )
    .await?;
    ensure!(
        matches!(response, airk_core::service::ControlResponse::Registered { project } if !project.paused),
        "fixture index was not resumed"
    );
    std::fs::write(claim_barrier.join("armed"), b"wait for the held claim")?;
    let wait_and_publish = async {
        let settled = async {
            let mut observe = tokio::time::interval(Duration::from_millis(20));
            while !claim_barrier.join("held").try_exists()? {
                observe.tick().await;
            }
            Ok::<(), anyhow::Error>(())
        };
        tokio::time::timeout(Duration::from_secs(3), settled).await??;
        std::fs::write(&path, changed)?;
        super::management_evidence::publish_job(&f, 2, airk_core::service::JobKind::Index, [83; 16])
            .await
    };
    let (confirmed, published) = tokio::join!(
        browser.call(
            "workbench.admission.claim",
            json!({"conversation_id":id(38),"click_id":browser_preview["click_id"]})
        ),
        async {
            let published = wait_and_publish.await;
            std::fs::write(claim_barrier.join("continue"), b"publication observed")?;
            published
        },
    );
    std::fs::write(&path, original)?;
    published?;
    let (status, confirmed) = confirmed?;
    assert_eq!(status, 200, "{confirmed}");
    assert_eq!(confirmed["result"]["status"], "turn");

    let after = workbench_session(&mut editor, "airk_list_files", &arguments)?;
    assert_eq!(after["selection"], before["selection"]);
    let before_members = before["publication_vector"]["members"]
        .as_array()
        .context("missing preview members")?;
    let after_members = after["publication_vector"]["members"]
        .as_array()
        .context("missing refreshed members")?;
    assert_eq!(before_members.len(), 2);
    assert_eq!(after_members.len(), 2);
    for (previous, current) in before_members.iter().zip(after_members) {
        assert_eq!(previous["index_id"], current["index_id"]);
        if current["index_id"] == json!(indexes[1]) {
            assert_ne!(
                previous["publication"]["token"],
                current["publication"]["token"]
            );
        } else {
            assert_eq!(previous, current);
        }
    }

    let refreshed_browser = browser
        .ok("workbench.prepare_turn", browser_refresh)
        .await?;
    let refreshed_editor = editor.call(json!({"prepare_turn":editor_refresh}))?;
    let expected_warning = json!([{"item_id":id(91),"status":"changed"}]);
    for actual in [&refreshed_browser, &refreshed_editor] {
        assert_eq!(actual["evidence_warnings"], expected_warning, "{actual}");
    }
    for (initial, refreshed) in [
        (&old_browser["outcome"], &refreshed_browser["outcome"]),
        (
            &old_editor["result"]["outcome"]["request"],
            &refreshed_editor["result"]["outcome"]["request"],
        ),
    ] {
        let original = initial["attachment_utf8"]
            .as_str()
            .context("original evidence bytes")?;
        assert!(original.contains(selected_text), "{original}");
        assert_eq!(refreshed["attachment_utf8"], original);
    }

    let change = json!([{"index_id":indexes[1],"status":"changed"}]);
    let waiting = json!({"conversation_id":id(42),"click_id":before_claim["click_id"]});
    let warning = browser
        .ok("workbench.admission.claim", waiting.clone())
        .await?;
    assert_eq!(
        warning,
        json!({"status":"snapshot_warning","sources":change})
    );
    let browser_address = json!({"owner_generation":before_claim["owner_generation"],
        "conversation_id":id(42),"click_id":before_claim["click_id"]});
    let (_, missing) = browser
        .call("workbench.turn.read", browser_address.clone())
        .await?;
    assert_eq!(missing["error"]["code"], "workbench_turn_not_found");
    let mut proceed = waiting;
    proceed["send_anyway"] = json!(true);
    assert_eq!(
        browser.ok("workbench.admission.claim", proceed).await?["status"],
        "turn"
    );
    let sent = browser
        .ok("workbench.turn.read", browser_address.clone())
        .await?;
    let attachment = before_claim["outcome"]["attachment_utf8"]
        .as_str()
        .context("frozen snapshot")?;
    assert_eq!(
        sent["turn"]["receipt"]["packet_id"],
        before_claim["outcome"]["receipt"]["packet_id"]
    );
    assert_eq!(
        sent["turn"]["receipt"]["packet_sha256"],
        format!("{:x}", Sha256::digest(attachment.as_bytes()))
    );
    browser.ok("workbench.turn.stop", browser_address).await?;

    let early_claim = editor_claim(&editor_early, &scope, id(43), id(44));
    let early = editor.call(early_claim.clone())?;
    assert_eq!(early, json!({"status":"snapshot_warning","sources":change}));
    assert_eq!(
        editor.call(json!({"read":{"conversation_id":id(43),"click_id":id(44)}}))?["code"],
        "workbench_turn_not_found"
    );
    let mut proceed = early_claim;
    proceed["workbench_admission_claim"]["prepared"]["send_anyway"] = json!(true);
    assert_eq!(editor.call(proceed)?["status"], "workbench_admission_held");
    let early_packet = &editor_early["result"]["outcome"]["request"];
    let sent = editor.call(editor_send(early_packet, id(43), id(44)))?;
    assert_eq!(sent["status"], "turn");
    assert_eq!(
        sent["turn"]["receipt"]["packet_id"],
        early_packet["packet_id"]
    );
    assert_eq!(
        sent["turn"]["receipt"]["packet_sha256"],
        early_packet["packet_sha256"]
    );
    editor.call(json!({"close_owner":{}}))?;
    f.assert_sources_unchanged()
}

/// This test uses the private recorder of the paired helper started below.
#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
#[test]
#[ignore = "requires the matched AIRK_TEST_WB_SCOPE_HOST_IMAGE helper test image"]
fn registered_click_reads_only_its_live_recording_on_three_transports() -> Result<()> {
    let image =
        PathBuf::from(std::env::var_os("AIRK_TEST_WB_SCOPE_HOST_IMAGE").context("matched helper")?);
    super::project_disposition::with_project_image(
        &image,
        |_| Ok(()),
        |f| super::super::common::block_on(read_registered_click(f)),
    )
}

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
async fn read_registered_click(f: &Fixture) -> Result<()> {
    use super::super::{airkctl_full, body, surface_closure};
    let project = f.projects[0];
    let selected = [0, 1, 3].map(|n| f.indexes[n]);
    let clock = pipe::clock(&f.control).await?;
    let selection = WindowScopeSelection {
        namespace: clock.namespace,
        expected_catalog_revision: clock.revision,
        index_ids: selected.to_vec(),
        project_ids: vec![project],
    };
    let listener = http::HttpMcpSession::start(&f.control, http::Scope::none())?;
    let browser = Browser {
        port: listener.endpoint.url.port(),
        token: airk_ipc::http_access::load(&f.control, &listener.endpoint)?,
        project,
    };
    let folder = Path::new(&f.registrations[0].root).join("api");
    let mut command = fixture_command_for(&f.candidate.with_file_name("airk.exe"));
    command
        .env("AIRK_TEST_SCOPE_RECORD_ACTIVITY", "1")
        .env("AIRK_TEST_SCOPE_BROWSER_CONTROL", &f.control)
        .env("AIRK_TEST_SCOPE_BROWSER_PROJECT", project.to_string())
        .env("AIRK_TEST_SCOPE_BROWSER_FOLDER", &folder);
    let mut helper = OwnedProcess::start_with_process_limit(command, 5)?;
    let stderr = helper.child.stderr.take().context("helper readiness")?;
    let ready = tokio::task::spawn_blocking(move || -> Result<_> {
        let mut reader = BufReader::new(stderr);
        let mut line = String::new();
        ensure!(
            reader.read_line(&mut line)? > 0 && line.trim_end() == "scope-browser-helper-ready",
            "fixture helper registration: {line}"
        );
        Ok(reader)
    });
    let _stderr = tokio::time::timeout(Duration::from_secs(8), ready).await???;
    let scope = browser.ok("workbench.scope", json!(selection)).await?;
    let address = browser
        .start_turn(&selection, &scope, &folder, id(44))
        .await?;
    let running = browser.live_turn(&address).await?;
    let recording = &running["turn"]["recording_address"];
    assert_eq!(
        recording["index_id"],
        json!(selected[0]),
        "registered turn lacks a recording address: {running}"
    );
    let session = recording["session_id"]
        .as_str()
        .context("registered session")?;
    browser.ok("workbench.turn.stop", address.clone()).await?;
    let query = json!({"recording_index":selected[0],"session":session,"capture":"outline"});
    let trail = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let page = surface_closure::browser_read(
                f,
                &listener.endpoint,
                project,
                &json!(selection),
                "trail_query",
                &query,
            )
            .await?;
            let rows = page["result"]["events"]
                .as_array()
                .context("trail events")?;
            if rows
                .iter()
                .any(|event| event.pointer("/row/event/kind") == Some(&json!("command_exit")))
            {
                return Ok::<_, anyhow::Error>(page);
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .context("host exit witness unavailable")??;
    let rows = trail["result"]["events"].as_array().context("trail")?;
    let witnessed: Vec<_> = rows
        .iter()
        .map(|r| {
            (
                r.pointer("/row/event/kind").and_then(Value::as_str),
                r.pointer("/row/witness/kind").and_then(Value::as_str),
            )
        })
        .collect();
    assert_eq!(
        witnessed,
        vec![
            (Some("command_launch"), Some("workbench_host")),
            (Some("agent_statement"), Some("client_stream")),
            (Some("command_exit"), Some("workbench_host"))
        ]
    );
    assert!(
        rows.iter()
            .all(|r| r.pointer("/row/turn_id") == address.get("click_id")
                && r.pointer("/row/session_id") == recording.get("session_id"))
    );
    assert_eq!(
        rows[0].pointer("/row/event/execution_id"),
        rows[2].pointer("/row/event/execution_id")
    );
    assert_eq!(
        rows[1].pointer("/row/event/statement_text"),
        Some(&Value::Null)
    );
    assert!(!trail.to_string().contains("fixture cwd verified"));
    let read = browser.ok("workbench.turn.read", address).await?;
    assert_eq!(&read["turn"]["recording_address"], recording);
    let mut editor = AgentParitySession::start(f)?;
    assert_eq!(
        editor.call(json!({"scope_select":{"selection":selection}}))?["status"],
        "scope"
    );
    let forged = json!({"recording_index":selected[0],"session":id(81),"capture":"outline"});
    for expected_query in [&query, &forged] {
        let expected = if expected_query == &query {
            trail.clone()
        } else {
            let missing = surface_closure::browser_read(
                f,
                &listener.endpoint,
                project,
                &json!(selection),
                "trail_query",
                &forged,
            )
            .await?;
            assert_eq!(missing["result"]["status"], "no_session");
            assert_eq!(missing["result"]["events"], json!([]));
            missing
        };
        assert_eq!(
            workbench_session(&mut editor, "trail_query", expected_query)?,
            expected
        );
        let indices = selected.map(|id| id.to_string());
        let args = expected_query.to_string();
        let (status, out, err) = airkctl_full(
            f,
            &[
                "tools",
                "call",
                "trail_query",
                "--index",
                &indices[0],
                "--index",
                &indices[1],
                "--index",
                &indices[2],
                "--output",
                "json",
                "--args",
                &args,
            ],
        )
        .await?;
        assert_eq!(status, 0, "{err}");
        assert_eq!(body(&serde_json::from_str(&out)?)?, expected);
    }
    Ok(())
}

// Both peers must execute the same installed fixture image. Keep all I2 framing,
// binary admission and Window recording on their production paths.
#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
#[test]
#[ignore = "requires the matching disposable editor recording libtest image"]
fn installed_editor_records_the_live_window_and_refuses_foreign_peers() -> Result<()> {
    let source = PathBuf::from(
        std::env::var_os("AIRK_TEST_WB_SCOPE_HOST_IMAGE").context("matched editor fixture")?,
    );
    super::project_disposition::with_project_image(
        &source,
        |_| Ok(()),
        |f| {
            let installed = f.candidate.with_file_name("airk.exe");
            const SESSION: &str =
                "cli::session::tests::editor_recording::pinned_editor_recording_session";
            let command = |image: &Path, entry: &str, control: &Path| {
                let mut command = fixture_child_command(image);
                command
                    .args(["--exact", entry, "--ignored", "--nocapture"])
                    .env_remove("AIRK_TEST_SCOPE_BROWSER_CONTROL")
                    .env_remove("AIRK_TEST_UI_PARITY_ROLE_TURNS")
                    .env_remove("AIRK_TEST_UI_PARITY_PERMISSIONS")
                    .env("AIRK_TEST_UI_EDITOR_CONTROL", control)
                    .env("AIRK_TEST_SCOPE_EDITOR_CONTROL", control)
                    .env("AIRK_TEST_UI_EDITOR_RECORDING", "1")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .creation_flags(0x08000000);
                command
            };
            let bad_state = f.owner.path().join("i4/state");
            std::fs::create_dir_all(&bad_state)?;
            for (image, entry, control, reason) in [
                (
                    source.as_path(),
                    SESSION,
                    f.control.as_path(),
                    "requires its pinned I4 helper and state",
                ),
                (
                    installed.as_path(),
                    SESSION,
                    f.owner.path(),
                    "requires a disposable state under test TEMP",
                ),
                (
                    installed.as_path(),
                    SESSION,
                    bad_state.as_path(),
                    "unverified editor recording fixture",
                ),
                (
                    installed.as_path(),
                    OWNER_TEST,
                    f.control.as_path(),
                    "launcher must be the pinned I4 helper",
                ),
            ] {
                let reply = command(image, entry, control).output()?;
                ensure!(
                    !reply.status.success()
                        && String::from_utf8_lossy(&reply.stderr).contains(reason),
                    "fixture must refuse {reason}: {}",
                    String::from_utf8_lossy(&reply.stderr)
                );
            }

            let mut launch = command(&installed, SESSION, &f.control);
            launch.stdout(Stdio::null());
            let mut child = OwnedProcess::start_with_process_limit(launch, 6)?;
            let mut input = child.child.stdin.take().context("editor input")?;
            let mut output = child.child.stderr.take().context("editor frames")?;
            let mut editor = AgentParitySession::spawn(
                &f.control,
                true,
                move |mut reader, mut server, _| {
                    let sender = std::thread::spawn(move || std::io::copy(&mut reader, &mut input));
                    let delivered = std::io::copy(&mut output, &mut server);
                    let closed = sender.join();
                    let exit = child.child.wait();
                    u8::from(
                        !matches!((delivered, closed, exit), (Ok(_), Ok(Ok(_)), Ok(status)) if status.success()),
                    )
                },
            )?;
            assert_eq!(
                editor.greeting["executable_sha256"],
                airk_cli::runtime_pair::digest_file(&installed)?
            );
            assert_eq!(editor.greeting["version"], env!("CARGO_PKG_VERSION"));
            let clock = super::super::common::block_on(pipe::clock(&f.control))?;
            let project = f.projects[0];
            let index = f.indexes[0];
            let selection = WindowScopeSelection {
                namespace: clock.namespace,
                expected_catalog_revision: clock.revision,
                project_ids: vec![project],
                index_ids: vec![index],
            };
            let scope = editor_scope(&mut editor, &selection)?;
            let hello = editor.call(json!({"hello":{"protocol":1,"owner_kind":"vscode_panel"}}))?;
            assert_eq!(hello["status"], "hello", "{hello}");
            let folder = Path::new(&f.registrations[0].root).join("api");
            let conversation = id(42);
            let click = id(43);
            editor_start(&mut editor, &scope, &folder, conversation, click)?;
            let address = json!({"conversation_id":conversation,"click_id":click});
            let active = editor_live_turn(&mut editor, &address)?;
            let recording = &active["turn"]["recording_address"];
            assert_eq!(recording["index_id"], json!(index), "{active}");
            let session = recording["session_id"]
                .as_str()
                .context("confirmed editor session")?;
            let stopped = editor.call(json!({"stop":address}))?;
            assert_ne!(stopped["status"], "refused", "{stopped}");
            let query = json!({"recording_index":index,"session":session,"capture":"outline"});
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                let trail = workbench_session(&mut editor, "trail_query", &query)?;
                let page = &trail["result"];
                let rows = page["events"].as_array().with_context(|| {
                    format!("recorded editor result missing its events: {trail}")
                })?;
                let kinds: Vec<_> = rows
                    .iter()
                    .map(|row| {
                        (
                            row.pointer("/row/event/kind").and_then(Value::as_str),
                            row.pointer("/row/witness/kind").and_then(Value::as_str),
                        )
                    })
                    .collect();
                if kinds.iter().any(|pair| pair.0 == Some("command_exit")) {
                    assert_eq!(
                        kinds,
                        [
                            (Some("command_launch"), Some("workbench_host")),
                            (Some("agent_statement"), Some("client_stream")),
                            (Some("command_exit"), Some("workbench_host"))
                        ]
                    );
                    assert!(
                        rows.iter()
                            .all(|row| row.pointer("/row/turn_id") == Some(&json!(click))
                                && row.pointer("/row/session_id") == Some(&json!(session)))
                    );
                    break;
                }
                ensure!(Instant::now() < deadline, "editor exit witness missing");
            }
            let narrow = WindowScopeSelection {
                index_ids: vec![f.indexes[1]],
                ..selection
            };
            let replacement = editor_scope(&mut editor, &narrow)?;
            assert_ne!(
                scope["selection"]["scope_identity"],
                replacement["selection"]["scope_identity"]
            );
            let denied = editor.call(json!({"invoke":{"argv":["tools","call","trail_query","--args",query.to_string()],"deadline_ms":15000}}))?;
            assert_eq!(denied["class"], "refused", "{denied}");
            assert_eq!(denied["stdout"], "");
            Ok(())
        },
    )
}
