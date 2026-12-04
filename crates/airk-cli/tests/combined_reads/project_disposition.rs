// SPDX-License-Identifier: Apache-2.0
//! One mixed-index save through the project browser, native CLI and framed editor.
use super::super::*;
use crate::common::i4_fixture::I4Fixture;

#[test]
fn project_disposition_returns_the_same_receipt_on_three_transports() -> Result<()> {
    let parent = std::env::temp_dir().canonicalize()?;
    let cli =
        std::env::var_os("AIRK_TEST_I4_AIRKCTL").context("select the built CLI for isolated I4")?;
    let install = I4Fixture::prepare(&parent, Path::new(&cli))?;
    let fixture = Fixture::seed_catalog(
        FixtureSeed {
            owner: tempfile::tempdir_in(&parent)?,
            candidate: install.airk.clone(),
            control: install.control.clone(),
            evidence_sources: false,
            isolated_i4: None,
        },
        FixtureTopology {
            dedicated_is_indexed: true,
            count: 4,
            removed_last_parent: None,
            shared: false,
            same_source_aliases: false,
            agent_code: false,
            whole_first_project: true,
        },
    )?;
    let service = install.start()?;
    let result = common::block_on(compare(&fixture));
    let stop = service.shutdown();
    result.and(stop)
}

async fn compare(f: &Fixture) -> Result<()> {
    let project = f.projects[0];
    let indices = [0usize, 1, 3];
    let selected = indices.map(|n| f.indexes[n]);
    let clock = pipe::clock(&f.control).await?;
    let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,"project_ids":[project],"index_ids":selected});
    let native = McpSession::start_scope(f, http::Scope::indexes([selected[0]]))?;
    let endpoint = native.transport.endpoint.clone();
    let mut evidence = Vec::new();
    for n in indices {
        let path = "api/policy.md";
        let response = workbench_cli(
            f,
            Some(&f.indexes[n].to_string()),
            "airk_file_info",
            &json!({"path":path}),
        )
        .await?;
        let member = if response["schema"] == "airk.combined-read/1" {
            member_body(&response, &response["members"][0])?
        } else {
            response
        };
        let info = member
            .get("content")
            .filter(|body| body.is_object())
            .unwrap_or(&member);
        let revision = info
            .pointer("/read/publication/token")
            .or(info.pointer("/publication/token"))
            .and_then(Value::as_str)
            .context("native source publication")?;
        let hash = info["content_hash"]
            .as_str()
            .context("native indexed file hash")?;
        evidence.push(json!({"id":Incarnation::from_bytes([80+n as u8;16]),"locator":{
            "index_id":f.indexes[n],"source_root_id":SourceRootId::from_identity(Incarnation::from_bytes([50+n as u8;16])),
            "publication":revision,"source_relative_path":path,"content_sha256":hash,"lines":null}}));
    }
    let note = Incarnation::from_bytes([75; 16]);
    let input = json!({"id":note,"index_id":selected[0],"selection":selection,"request":{
        "action":"save","disposition":"hold_sign_off","author":"QA reviewer","text":"Retest the archive output.","evidence":evidence}});
    let browser = surface_closure::browser(
        f,
        &endpoint,
        project,
        "workbench.record.disposition",
        input.clone(),
    )
    .await?;
    assert_eq!(browser["status"], "saved", "{browser}");
    assert_eq!(browser["evidence"].as_array().unwrap().len(), 3);
    let raw = Ctl::new()
        .without_installation()
        .arg("--service-runtime-dir")
        .arg(&f.control)
        .args(["records", "owner", "--output", "json"])
        .input(
            json!({"action":"project_disposition","project":project,"request":input}).to_string(),
        )
        .output()?;
    ensure!(
        raw.status.success(),
        "CLI: {}",
        String::from_utf8_lossy(&raw.stderr)
    );
    assert_eq!(serde_json::from_slice::<Value>(&raw.stdout)?, browser);
    let mut editor = AgentParitySession::spawn(
        &f.control,
        true,
        airkctl::cli::session::serve_record_fixture,
    )?;
    let frame = json!({"project_disposition":{"project":project,"request":input}});
    assert_eq!(
        editor.call(frame.clone())?["code"],
        "workbench_disposition_scope_changed"
    );
    assert_eq!(
        editor.call(json!({"scope_select":{"selection":selection}}))?["status"],
        "scope"
    );
    let response = editor.call(frame.clone())?;
    assert_eq!(response["status"], "project_disposition", "{response}");
    assert_eq!(response["result"], browser);
    let mut reopened = input.clone();
    reopened["request"] = json!({"action":"reopen"});
    let open = surface_closure::browser(
        f,
        &endpoint,
        project,
        "workbench.record.disposition",
        reopened.clone(),
    )
    .await?;
    assert_eq!(open["citations"].as_array().unwrap().len(), 3);
    assert!(open.get("text").is_none());
    reopened["selection"]["index_ids"] = json!([selected[0], selected[2]]);
    let narrowed = surface_closure::browser(
        f,
        &endpoint,
        project,
        "workbench.record.disposition",
        reopened.clone(),
    )
    .await?;
    assert_eq!(
        narrowed["citations"][1],
        json!({"status":"unavailable","id":evidence[1]["id"],"reason":"out_of_scope"})
    );
    assert_eq!(
        editor.call(json!({"scope_select":{"selection":reopened["selection"]}}))?["status"],
        "scope"
    );
    assert_eq!(
        editor.call(frame)?["code"],
        "workbench_disposition_scope_changed"
    );
    reopened["request"] = json!({"action":"read_detail","record_id":note});
    let detail = surface_closure::browser(
        f,
        &endpoint,
        project,
        "workbench.record.disposition",
        reopened.clone(),
    )
    .await?;
    assert_eq!(
        detail,
        json!({"status":"note_detail","id":note,"text":"Retest the archive output."})
    );
    let mut refused = input.clone();
    refused["selection"] = reopened["selection"].clone();
    let outcome = surface_closure::browser(
        f,
        &endpoint,
        project,
        "workbench.record.disposition",
        refused,
    )
    .await
    .unwrap_err();
    assert!(
        outcome
            .to_string()
            .contains("workbench_disposition_out_of_scope"),
        "{outcome:#}"
    );
    let mut stale = input;
    stale["request"]["evidence"][1]["locator"]["publication"] =
        evidence[0]["locator"]["publication"].clone();
    let outcome =
        surface_closure::browser(f, &endpoint, project, "workbench.record.disposition", stale)
            .await
            .unwrap_err();
    assert!(
        outcome
            .to_string()
            .contains("workbench_disposition_stale_publication"),
        "{outcome:#}"
    );
    Ok(())
}
