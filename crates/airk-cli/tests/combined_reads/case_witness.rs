// SPDX-License-Identifier: Apache-2.0
//! The installed foreground producer, canonical qualification and real project transports.
use super::super::*;
use common::i4_fixture::I4Fixture;

#[test]
fn installed_case_witness_checks_the_run_and_reopens_the_exact_decision() -> Result<()> {
    let parent = std::env::temp_dir().canonicalize()?;
    let installed = I4Fixture::prepare(&parent, &std::env::current_exe()?)?;
    let client = installed.airkctl.clone();
    let pointer = installed.pointer.clone();
    let fixture = Fixture::seed_catalog(
        FixtureSeed {
            owner: tempfile::tempdir_in(&parent)?,
            candidate: installed.airk.clone(),
            control: installed.control.clone(),
            evidence_sources: false,
            isolated_i4: None,
        },
        FixtureTopology {
            dedicated_is_indexed: true,
            count: 3,
            removed_last_parent: None,
            shared: false,
            same_source_aliases: false,
            agent_code: false,
            whole_first_project: true,
        },
    )?;
    let build = Path::new(&fixture.registrations[0].root).join("api/case-exporter.exe");
    let fixture_executable =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/case_witness_fixture/exporter.rs");
    let compiler = std::process::Command::new("rustc")
        .args(["--edition", "2024", "--crate-name", "case_export_fixture"])
        .arg(fixture_executable)
        .arg("-o")
        .arg(&build)
        .output()?;
    ensure!(
        compiler.status.success(),
        "fixture compile: {}",
        String::from_utf8_lossy(&compiler.stderr)
    );
    let service = installed.start()?;
    let outcome = common::block_on(journey(&fixture, &client, &pointer, &build));
    let stop = service.shutdown();
    match (outcome, stop) {
        (Err(error), Err(cleanup)) => {
            Err(error.context(format!("I4 cleanup also failed: {cleanup:#}")))
        }
        (outcome, stop) => outcome.and(stop),
    }
}

async fn journey(f: &Fixture, client: &Path, pointer: &Path, build: &Path) -> Result<()> {
    let index = f.indexes[0];
    let project = f.projects[0];
    let clock = pipe::clock(&f.control).await?;
    let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
                            "index_ids":[index], "project_ids":[project]});
    let root = SourceRootId::from_identity(Incarnation::from_bytes([50; 16]));
    let fixture_path = Path::new(&f.registrations[0].root).join("api/policy.md");
    let fixture_bytes = fs::read(&fixture_path)?;
    let info = workbench_cli(
        f,
        Some(&index.to_string()),
        "airk_file_info",
        &json!({"path":"api/policy.md"}),
    )
    .await?;
    let member = if info["schema"] == "airk.combined-read/1" {
        member_body(&info, &info["members"][0])?
    } else {
        info
    };
    let file = member
        .get("content")
        .filter(|value| value.is_object())
        .unwrap_or(&member);
    let publication = file
        .pointer("/read/publication/token")
        .or(file.pointer("/publication/token"))
        .and_then(Value::as_str)
        .context("indexed fixture publication")?;
    let build_hash = airk_cli::runtime_pair::digest_file(build)?;
    let fixture_hash = airk_cli::runtime_pair::digest_file(&fixture_path)?;
    let locator = json!({"index_id":index,"source_root_id":root,"source_relative_path":"api/policy.md",
        "publication":publication,"content_sha256":fixture_hash,"lines":null});
    let declaration = json!({"selection":selection,"index_id":index,"project_id":project,
        "build":{"source_root_id":root,"relative_path":"api/case-exporter.exe",
                 "artifact_sha256":build_hash,"declared_revision":"fixture"},
        "fixture":locator,"format":"manuscript_docx",
        "assertions":[{"expect":"present","literal":"Original isolated source."},
                      {"expect":"absent","literal":"AMBER LANTERN"}]});
    let writer = fs::OpenOptions::new().write(true).open(build)?;
    let (status, custody) = run_fixture_client(client, pointer, &declaration)?;
    drop(writer);
    assert_ne!(status, 0);
    assert_eq!(custody["code"], "custody_unavailable", "{custody}");

    let (launch, run) = run_fixture_client(client, pointer, &declaration)?;
    if launch != 0 {
        let observed = inspect_output_stage(&f.control);
        anyhow::bail!("installed producer refused: {run}; case output stage: {observed:?}");
    }
    assert_eq!(run["status"], "recorded", "{run}");
    let run_id = run["run_id"].clone();

    let native = McpSession::start_scope(f, http::Scope::indexes([index]))?;
    let endpoint = native.transport.endpoint.clone();
    let mut editor = AgentParitySession::spawn(
        &f.control,
        true,
        airkctl::cli::session::serve_record_fixture,
    )?;
    assert_eq!(
        editor.call(json!({"scope_select":{"selection":selection}}))?["status"],
        "scope"
    );
    let id = Incarnation::from_bytes([77; 16]);
    let request = |operation: Value| json!({"id":id,"index_id":index,"selection":selection,"request":operation});
    let browser = |input| {
        surface_closure::browser(f, &endpoint, project, "workbench.record.disposition", input)
    };
    let show = request(json!({"action":"read_case_run","run_id":run_id}));
    let detailed = browser(show.clone()).await?;
    assert_eq!(detailed["status"], "case_run_detail", "{detailed}");
    assert_eq!(
        detailed["availability"]["status"], "qualified",
        "{detailed}"
    );
    assert_eq!(detailed["receipt"]["fixture"], locator);
    assert_eq!(detailed["receipt"]["build"]["artifact_sha256"], build_hash);
    assert_eq!(detailed["receipt"]["assertions"][0]["outcome"], "passed");
    assert_eq!(detailed["receipt"]["assertions"][1]["outcome"], "passed");
    assert_eq!(native_result(f, project, &show)?, detailed);
    let cli_show = Ctl::new()
        .without_installation()
        .arg("--service-runtime-dir")
        .arg(&f.control)
        .args([
            "case",
            "show",
            run_id.as_str().context("case run id")?,
            "--output",
            "json",
        ])
        .input(json!({"selection":selection,"index_id":index,"project_id":project}).to_string())
        .output()?;
    ensure!(
        cli_show.status.success(),
        "CLI case show: {}",
        String::from_utf8_lossy(&cli_show.stderr)
    );
    assert_eq!(serde_json::from_slice::<Value>(&cli_show.stdout)?, detailed);
    assert_eq!(
        editor.call(json!({"project_disposition":{"project":project,"request":show}}))?["result"],
        detailed
    );

    let reviewed: airk_core::workbench_records::CaseRunDeclaration =
        serde_json::from_value(declaration.clone())?;
    let case = serde_json::to_value(reviewed.reviewed_case()?)?;
    let qualify = |reference: Value, case: Value| {
        request(json!({"action":"qualify_case","run_id":reference,"case":case}))
    };
    let expected = [
        (
            "build_mismatch",
            "/build/artifact_sha256",
            json!("f".repeat(64)),
        ),
        (
            "fixture_changed",
            "/fixture/content_sha256",
            json!("f".repeat(64)),
        ),
        ("format_mismatch", "/format", json!("archive")),
        (
            "assertions_mismatch",
            "/assertions/1/literal_sha256",
            json!("f".repeat(64)),
        ),
    ];
    for (reason, field, value) in expected {
        let mut wrong = case.clone();
        *wrong.pointer_mut(field).context("case test field")? = value;
        assert_case_refusal(browser(qualify(run_id.clone(), wrong)).await?, reason);
    }
    let absent = json!(Incarnation::from_bytes([88; 16]));
    assert_case_refusal(
        browser(qualify(absent.clone(), case.clone())).await?,
        "no_witnessed_run",
    );
    let mut outside = qualify(run_id.clone(), case.clone());
    outside["index_id"] = json!(f.indexes[1]);
    assert_case_refusal(browser(outside).await?, "out_of_scope");

    let outside_root = json!(SourceRootId::from_identity(Incarnation::from_bytes(
        [89; 16]
    )));
    for field in ["/build/source_root_id", "/fixture/source_root_id"] {
        let mut outside = case.clone();
        *outside
            .pointer_mut(field)
            .context("case scope test field")? = outside_root.clone();
        for candidate in [&run_id, &absent] {
            let qualify = qualify(candidate.clone(), outside.clone());
            let accept = request(
                json!({"action":"accept_case","run_id":candidate,"case":outside,
                                       "author":"Local QA","text":"Outside the granted scope."}),
            );
            for input in [qualify, accept] {
                let rejected = browser(input.clone()).await?;
                assert_case_refusal(rejected.clone(), "out_of_scope");
                assert_eq!(native_result(f, project, &input)?, rejected);
                assert_eq!(
                    editor
                        .call(json!({"project_disposition":{"project":project,"request":input}}))?
                        ["result"],
                    rejected,
                );
            }
        }
    }

    let mut failed_case = declaration.clone();
    failed_case["assertions"][1]["literal"] = json!("boundaryneedle");
    let (status, failed) = run_fixture_client(client, pointer, &failed_case)?;
    ensure!(
        status == 0,
        "failed check must still record evidence: {failed}"
    );
    let failed_case: airk_core::workbench_records::CaseRunDeclaration =
        serde_json::from_value(failed_case)?;
    let failed_run = failed["run_id"].clone();
    let failed = qualify(
        failed_run.clone(),
        serde_json::to_value(failed_case.reviewed_case()?)?,
    );
    assert_case_refusal(browser(failed).await?, "assertion_failed");

    let accept = request(json!({"action":"accept_case","run_id":run_id,"case":case,
                                "author":"Local QA","text":"Accept this checked fixture."}));
    let saved = browser(accept.clone()).await?;
    assert_eq!(saved["status"], "case_accepted", "{saved}");
    assert_eq!(native_result(f, project, &accept)?, saved);
    assert_eq!(
        editor.call(json!({"project_disposition":{"project":project,"request":accept}}))?["result"],
        saved
    );
    let reopen = request(json!({"action":"reopen_case"}));
    let original = browser(reopen.clone()).await?;
    assert_eq!(original["recorded_by"], "Local QA");
    assert_eq!(original["availability"]["status"], "qualified");
    assert!(original.get("text").is_none());
    let note = browser(request(json!({"action":"read_case_detail","record_id":id}))).await?;
    assert_eq!(
        note,
        json!({"status":"note_detail","id":id,"text":"Accept this checked fixture."})
    );
    let evidence_id = &original["evidence_id"];
    let linked_detail = request(json!({"action":"read_case_detail","record_id":evidence_id}));
    assert_eq!(browser(linked_detail.clone()).await?, detailed);
    let mut stale = qualify(
        run_id.clone(),
        serde_json::to_value(reviewed.reviewed_case()?)?,
    );
    assert!(stale["request"]["case"]["fixture"]["publication"] == publication);
    let current = stale["selection"]["expected_catalog_revision"]
        .as_u64()
        .context("current catalog revision")?;
    stale["selection"]["expected_catalog_revision"] =
        json!(current.checked_add(1).context("stale catalog revision")?);
    assert_case_refusal(native_result(f, project, &stale)?, "stale");
    assert_case_refusal(
        editor.call(json!({"project_disposition":{"project":project,"request":stale}}))?["result"]
            .clone(),
        "stale",
    );

    let output = f.control.join("workbench-records").join(
        detailed["receipt"]["output"]["locator"]
            .as_str()
            .context("output locator")?,
    );
    let original_output = fs::read(&output)?;
    fs::write(&output, b"earlier output bytes")?;
    assert_eq!(
        browser(reopen.clone()).await?["availability"]["reason"],
        "output_not_from_run"
    );
    fs::write(&output, original_output)?;
    fs::write(&fixture_path, b"fixture changed after case acceptance")?;
    let changed = browser(reopen.clone()).await?;
    assert_eq!(changed["availability"]["status"], "qualified");
    assert_eq!(changed["fixture_status"], "changed", "{changed}");
    assert_eq!(changed["recorded_by"], "Local QA");
    let retained = browser(linked_detail.clone()).await?;
    assert_eq!(retained["receipt"], detailed["receipt"]);
    assert_eq!(retained["fixture_status"], "changed");

    let mut accept_changed = request(json!({
        "action":"accept_case","run_id":run_id,"case":case,
        "author":"Local QA","text":"Accept the exact witnessed fixture."
    }));
    accept_changed["id"] = json!(Incarnation::from_bytes([98; 16]));
    let accepted = browser(accept_changed.clone()).await?;
    assert_eq!(accepted["status"], "case_accepted", "{accepted}");
    assert_eq!(accepted["fixture_status"], "changed");
    assert_eq!(accepted["case_id"], detailed["receipt"]["case_id"]);
    assert_eq!(native_result(f, project, &accept_changed)?, accepted);
    assert_eq!(
        editor.call(json!({"project_disposition":{"project":project,"request":accept_changed}}))?["result"],
        accepted
    );
    fs::write(fixture_path, fixture_bytes)?;

    let database_path = f.control.join("workbench-records/records.sqlite3");
    airk_ipc::endpoint::require_owner_private(&database_path)?;
    let database = Connection::open_with_flags(
        database_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    let evidence_id = evidence_id.as_str().context("case evidence id")?;
    let run_id = run_id.as_str().context("case run id")?;
    let (original_evidence, original_digest): (Vec<u8>, Vec<u8>) = database.query_row(
        "SELECT payload_json, payload_sha256 FROM wb_record WHERE index_id=?1 AND id=?2",
        params![index.to_string(), evidence_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let substituted_evidence = substitute_case_link(&original_evidence, run_id, failed_run)?;
    let substituted_digest = airk_core::workbench_records::payload_digest(
        airk_core::workbench_records::RECORD_SCHEMA,
        &substituted_evidence,
    );
    let update_link = |database: &Connection, payload: &[u8], digest: &[u8]| -> Result<()> {
        assert_eq!(
            database.execute(
                "UPDATE wb_record SET payload_json=?1, payload_sha256=?2 WHERE index_id=?3 AND id=?4",
                params![payload, digest, index.to_string(), evidence_id],
            )?,
            1,
        );
        Ok(())
    };
    update_link(
        &database,
        &substituted_evidence,
        substituted_digest.as_bytes(),
    )?;
    let mut expected = original.clone();
    expected["availability"] = json!({"status":"unavailable","reason":"output_not_from_run"});
    assert_eq!(browser(reopen.clone()).await?, expected);
    assert_case_refusal(browser(linked_detail.clone()).await?, "output_not_from_run");
    assert_eq!(
        browser(request(json!({"action":"read_case_detail","record_id":id}))).await?,
        note,
    );

    update_link(&database, &original_evidence, &original_digest)?;
    assert_eq!(browser(reopen.clone()).await?, original);
    assert_eq!(
        database.execute(
            "DELETE FROM wb_trail_event WHERE index_id=?1 AND id=?2",
            params![index.to_string(), run_id],
        )?,
        1,
    );
    expected["availability"]["reason"] = json!("no_witnessed_run");
    assert_eq!(browser(reopen).await?, expected);
    assert_case_refusal(browser(linked_detail).await?, "no_witnessed_run");
    Ok(())
}

fn substitute_case_link(bytes: &[u8], run_id: &str, replacement_run: Value) -> Result<Vec<u8>> {
    use airk_core::workbench_records::{RecordBody, WorkRecord};

    let mut evidence = WorkRecord::decode(bytes)?;
    let RecordBody::SelectedEvidence { witnesses, .. } = &mut evidence.body else {
        anyhow::bail!("saved case must link a SelectedEvidence row");
    };
    assert_eq!(witnesses.len(), 1);
    assert_eq!(witnesses[0].event_id.to_string(), run_id);
    witnesses[0].event_id = serde_json::from_value(replacement_run)?;
    Ok(serde_json::to_vec(&evidence)?)
}

fn inspect_output_stage(control: &Path) -> Result<Vec<(String, u64)>> {
    let directory = control.join("workbench-records").join("case-outputs");
    let mut observed = Vec::new();
    for run in fs::read_dir(directory)? {
        let run = run?;
        for name in ["output.part", "output.docx"] {
            let file = run.path().join(name);
            if file.try_exists()? {
                airk_ipc::endpoint::require_owner_private(&file)?;
                observed.push((name.to_owned(), fs::metadata(&file)?.len()));
                if name == "output.docx" {
                    let parsed = airk_kernel::extraction::docx_main_text_matches(
                        &fs::read(file)?,
                        ["Original isolated source.", "AMBER LANTERN"],
                    )?;
                    ensure!(
                        parsed == [true, false],
                        "unexpected produced markers: {parsed:?}"
                    );
                }
            }
        }
    }
    Ok(observed)
}

fn assert_case_refusal(receipt: Value, reason: &str) {
    assert_eq!(
        receipt,
        json!({"status":"case_unavailable","reason":reason})
    );
}

fn native_result(f: &Fixture, project: QueryProjectId, input: &Value) -> Result<Value> {
    let output = Ctl::new()
        .without_installation()
        .arg("--service-runtime-dir")
        .arg(&f.control)
        .args(["records", "owner", "--output", "json"])
        .input(
            json!({"action":"project_disposition","project":project,"request":input}).to_string(),
        )
        .output()?;
    ensure!(
        output.status.success(),
        "CLI case operation: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn run_fixture_client(client: &Path, pointer: &Path, declaration: &Value) -> Result<(u8, Value)> {
    use std::io::Write;
    let scratch = tempfile::tempdir_in(pointer.parent().context("I4 pointer parent")?)?;
    let input = scratch.path().join("declaration.json");
    let output = scratch.path().join("receipt.json");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&input)?;
    file.write_all(&serde_json::to_vec(declaration)?)?;
    drop(file);
    let launched = std::process::Command::new(client)
        .args([
            "--ignored",
            "--nocapture",
            "--exact",
            "combined_reads::case_witness::case_client_worker",
        ])
        .env("AIRK_CASE_TEST_POINTER", pointer)
        .env("AIRK_CASE_TEST_INPUT", &input)
        .env("AIRK_CASE_TEST_OUTPUT", &output)
        .output()?;
    ensure!(
        launched.status.success(),
        "fixture command worker: {} {}",
        String::from_utf8_lossy(&launched.stdout),
        String::from_utf8_lossy(&launched.stderr)
    );
    let result: (u8, Value) = serde_json::from_slice(&fs::read(output)?)?;
    if result.0 != 0 {
        eprintln!(
            "Fixture client: {}",
            String::from_utf8_lossy(&launched.stderr)
        );
    }
    Ok(result)
}

#[test]
#[ignore = "invoked as the exact installed I4 fixture client image"]
fn case_client_worker() -> Result<()> {
    let pointer = PathBuf::from(std::env::var_os("AIRK_CASE_TEST_POINTER").context("I4 pointer")?);
    let parent = pointer.parent().context("fixture pointer parent")?;
    let control = parent.parent().context("I4 fixture root")?.join("state");
    let input = std::env::var_os("AIRK_CASE_TEST_INPUT").context("case input")?;
    let output = std::env::var_os("AIRK_CASE_TEST_OUTPUT").context("case output")?;
    let mut bytes = fs::File::open(input)?;
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let status = airkctl::install::with_fixture_discovery(
        move || {
            airkctl::install::read(&pointer, |signing, _| {
                if matches!(signing, airk_core::install_record::Signing::Windows { publisher, identity_eku }
                if publisher == "AIRK disposable I4 fixture" && identity_eku == "0.0")
                {
                    Ok(())
                } else {
                    Err((
                        "unverified_fixture".into(),
                        "expected isolated I4 fixture signature".into(),
                    ))
                }
            })
        },
        || {
            let args = [
                "airk",
                "--service-runtime-dir",
                control.to_str().unwrap(),
                "--output",
                "json",
                "case",
                "run",
            ];
            let mut io = airkctl::cli::Io {
                read_attempt: None,
                stdin: &mut bytes,
                stdout: &mut stdout,
                stderr: &mut stderr,
                full_responses: true,
                window: None,
            };
            airkctl::cli::run(args.into_iter().map(Into::into).collect(), &mut io)
        },
    );
    let receipt: Value = serde_json::from_slice(if status == 0 { &stdout } else { &stderr })?;
    fs::write(output, serde_json::to_vec(&(status, receipt))?)?;
    Ok(())
}
