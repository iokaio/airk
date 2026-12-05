// SPDX-License-Identifier: Apache-2.0
//! Board 11 runs the checked-in patched writer through the installed native case command.
use super::super::*;
use common::i4_fixture::I4Fixture;

const FIXTURE: &str = "fixtures/two-scene.fixture.json";
const BUILD: &str = "reviews/case-exporter.exe";

fn compile_writer(repo: &Path, destination: &Path, scratch: &Path) -> Result<()> {
    let sources = repo.join("crates/airk-cli/tests/case_witness_fixture");
    for name in ["role_exporter.rs", "docx.rs"] {
        fs::copy(sources.join(name), scratch.join(name))?;
    }
    fs::copy(
        repo.join("fixtures/workbench-v2/workspace/manuscript/revisions/patched/docx_writer.rs"),
        scratch.join("docx_writer.rs"),
    )?;
    let json = PathBuf::from(
        std::env::var_os("AIRK_UI_REVIEW_SERDE_JSON")
            .context("select serde_json from the matched Cargo fixture receipt")?,
    )
    .canonicalize()?;
    let deps = std::env::current_exe()?
        .canonicalize()?
        .parent()
        .context("test dependency directory")?
        .to_owned();
    ensure!(
        json.parent() == Some(deps.as_path())
            && json
                .extension()
                .is_some_and(|extension| extension == "rlib")
            && json
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("libserde_json-")),
        "expected the compiled fixture dependency"
    );
    fs::create_dir_all(destination.parent().context("writer destination")?)?;
    let output = Command::new("rustc")
        .current_dir(scratch)
        .args([
            "--edition",
            "2024",
            "--crate-name",
            "role_exporter",
            "role_exporter.rs",
            "--extern",
        ])
        .arg(format!("serde_json={}", json.display()))
        .arg("-L")
        .arg(format!("dependency={}", deps.display()))
        .arg("-o")
        .arg(destination)
        .output()?;
    ensure!(
        output.status.success(),
        "role writer compile: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

async fn fixture_publication(fixture: &Fixture) -> Result<String> {
    let index = fixture.indexes[2];
    let info = workbench_cli(
        fixture,
        Some(&index.to_string()),
        "airk_file_info",
        &json!({"path":FIXTURE}),
    )
    .await?;
    let member = if info["schema"] == "airk.combined-read/1" {
        member_body(&info, &info["members"][0])?
    } else {
        info
    };
    let file = member
        .get("content")
        .filter(|v| v.is_object())
        .unwrap_or(&member);
    file
        .pointer("/read/publication/token")
        .or(file.pointer("/publication/token"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .context("indexed two-scene publication")
}

pub(super) async fn witness(
    fixture: &Fixture,
    installed: &I4Fixture,
    repo: &Path,
    project: &str,
    console: bool,
) -> Result<Value> {
    let index = fixture.indexes[2];
    let folder = Path::new(&fixture.registrations[2].root);
    let scratch = tempfile::tempdir_in(installed.root.join("tmp"))?;
    let executable = folder.join(BUILD);
    compile_writer(repo, &executable, scratch.path())?;
    let clock = pipe::clock(&installed.control).await?;
    let connection = Connection::open_with_flags(
        installed.control.join("service-1.4.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let source: String = connection.query_row(
        "SELECT id FROM index_sources WHERE index_id=?1",
        [index.to_string()],
        |row| row.get(0),
    )?;
    drop(connection);
    let publication = fixture_publication(fixture).await?;
    let build_hash = airk_cli::runtime_pair::digest_file(&executable)?;
    let fixture_hash = airk_cli::runtime_pair::digest_file(&folder.join(FIXTURE))?;
    let declaration = json!({"selection":{"namespace":clock.namespace,"expected_catalog_revision":clock.revision,"index_ids":[index],"project_ids":[project]},
        "index_id":index,"project_id":project,"build":{"source_root_id":source,"relative_path":BUILD,
        "artifact_sha256":build_hash,"declared_revision":"c41d7a0"},"fixture":{"index_id":index,"source_root_id":source,
        "source_relative_path":FIXTURE,"publication":publication,"content_sha256":fixture_hash,"lines":null},"format":"manuscript_docx",
        "assertions":[{"expect":"present","literal":"BLUE HARBOR"},{"expect":"absent","literal":"AMBER LANTERN"}]});
    fs::write(
        installed.root.join("tmp/role-case-input.json"),
        serde_json::to_vec(&declaration)?,
    )?;
    let mut producer = fixture_child_command(&installed.airkctl);
    if console {
        producer.env_clear();
        for name in ["SYSTEMROOT", "WINDIR", "COMSPEC", "TEMP", "TMP"] {
            if let Some(value) = std::env::var_os(name) {
                producer.env(name, value);
            }
        }
        producer
            .arg("--service-runtime-dir")
            .arg(&installed.control)
            .args(["--output", "json", "case", "run"])
            .stdin(fs::File::open(
                installed.root.join("tmp/role-case-input.json"),
            )?);
    } else {
        producer
            .args([
                "--ignored",
                "--nocapture",
                "--exact",
                "workbench::host::tests::role_case_producer",
            ])
            .env("AIRK_TEST_SCOPE_BROWSER_CONTROL", &installed.control);
    }
    let outcome = producer.output()?;
    ensure!(
        outcome.status.success(),
        "installed case producer: {} {}",
        String::from_utf8_lossy(&outcome.stdout),
        String::from_utf8_lossy(&outcome.stderr)
    );
    let recorded: Value = if console {
        serde_json::from_slice(&outcome.stdout)?
    } else {
        serde_json::from_slice(&fs::read(installed.root.join("tmp/role-case-run.json"))?)?
    };
    ensure!(
        recorded["status"] == "recorded" && recorded["run_id"].is_string(),
        "case witness did not record the role run"
    );
    if console {
        // The entire root belongs to the disposable I4 fixture. Both terminal widths now
        // select a new indexed revision of the source for the same recorded case.
        let path = folder.join(FIXTURE);
        let mut changed = fs::read(&path)?;
        changed.push(b'\n');
        fs::write(path, changed)?;
        fixture_pause(fixture, 2, false).await?;
        super::management_evidence::publish_job(
            fixture,
            2,
            airk_core::service::JobKind::Index,
            [0x95; 16],
        )
        .await?;
        ensure!(
            fixture_publication(fixture).await? != publication,
            "expected a later fixture publication"
        );
    }
    Ok(json!({"run":recorded["run_id"],"index":index,"build":build_hash,"fixture":fixture_hash}))
}
