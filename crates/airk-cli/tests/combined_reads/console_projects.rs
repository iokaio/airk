// SPDX-License-Identifier: Apache-2.0
//! The real console opens projects that have no saved default indexes (decision 154).
use super::super::*;
use std::os::windows::process::CommandExt;

const UNFINISHED: usize = 4;
const UNPUBLISHED: usize = 1;

/// The first Workbench screen and the indexes that the console's Search was admitted to.
struct Opened {
    screen: String,
    indexes: Vec<IndexId>,
}

fn open_console(fixture: &Fixture, project: QueryProjectId, name: &str) -> Result<Opened> {
    let python = std::env::var_os("AIRK_TEST_UI_PYTHON").context("select Python with pywin32")?;
    let installation = fixture
        .isolated_i4
        .as_ref()
        .context("isolated console fixture")?;
    let lane = installation.root.join(format!("{name}.jsonl"));
    let opening = installation.root.join(format!("{name}.txt"));
    let run = fixture_child_command(python)
        .creation_flags(0x0800_0000)
        .args(["-B", "scripts/ui-review/search_parity.py"])
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .arg(&installation.airkctl)
        .arg(&fixture.control)
        .arg(&fixture.registrations[0].root)
        .arg("/search boundaryneedle")
        .arg(&lane)
        .arg(project.to_string())
        .arg("--opening")
        .arg(&opening)
        .output()?;
    ensure!(
        run.status.success(),
        "the console did not open {name}: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let search = fs::read_to_string(lane)?
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<std::result::Result<Vec<_>, _>>()?
        .into_iter()
        .find(|row| row["structuredContent"]["schema"] == "airk.combined-read/1")
        .context("console Search response missing")?;
    Ok(Opened {
        screen: fs::read_to_string(opening)?,
        indexes: serde_json::from_value(body(&search)?["selection"]["index_ids"].clone())?,
    })
}

/// The members that the browser Workbench reads, from the project read that it uses.
async fn browser_indexes(fixture: &Fixture, project: QueryProjectId) -> Result<Vec<IndexId>> {
    let id = project.to_string();
    let (code, stdout, stderr) =
        airkctl_full(fixture, &["project", &id, "--output", "json"]).await?;
    ensure!(code == 0, "project read refused: {stderr}");
    let described: Value = serde_json::from_str(&stdout)?;
    described["members"]
        .as_array()
        .context("project members")?
        .iter()
        .filter(|member| member["state"] == "catalogued")
        .map(|member| Ok(serde_json::from_value(member["index_id"].clone())?))
        .collect()
}

/// The folder setup that `airk library setup` applies.
fn set_up_folder(fixture: &Fixture) -> Result<(QueryProjectId, IndexId)> {
    let source = fixture.owner.path().join("survey");
    fs::create_dir(&source)?;
    fs::write(source.join("notes.md"), "# boundaryneedle survey\n")?;
    let root = source.to_str().context("setup root")?;
    let installation = fixture
        .isolated_i4
        .as_ref()
        .context("isolated console fixture")?;
    let setup = fixture_child_command(&installation.airkctl)
        .creation_flags(0x0800_0000)
        .arg("--service-runtime-dir")
        .arg(&fixture.control)
        .arg("--data-dir")
        .arg(installation.root.join("data"))
        .args([
            "library", "setup", "--root", root, "--name", "Survey", "--watch", "off", "--apply",
            "--output", "json",
        ])
        .output()?;
    ensure!(
        setup.status.success(),
        "setup refused: {} / {}",
        String::from_utf8_lossy(&setup.stdout),
        String::from_utf8_lossy(&setup.stderr)
    );
    let connection = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
    let (project, index): (String, String) = connection.query_row(
        "SELECT m.project_id,m.index_id FROM project_index_memberships m \
         JOIN index_definitions i ON i.id=m.index_id WHERE i.name='Survey'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok((project.parse()?, index.parse()?))
}

#[tokio::test]
async fn console_opens_projects_without_saved_defaults() -> Result<()> {
    let fixture = Fixture::with_indexes(false, 5)?;
    let empty = QueryProjectId::from_identity(Incarnation::from_bytes([29; 16]));
    {
        let catalog = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
        catalog.execute(
            "INSERT INTO query_projects VALUES(?1,'Empty project',1,1,1)",
            [empty.to_string()],
        )?;
        catalog.execute(
            "UPDATE index_definitions SET source_import_state='pending_metadata' WHERE id=?1",
            [fixture.indexes[UNFINISHED].to_string()],
        )?;
    }
    let _service = fixture.start().await?;
    let (survey, survey_index) = set_up_folder(&fixture)?;

    for (name, project, expected) in [
        ("setup", survey, vec![survey_index]),
        ("one-index", fixture.projects[2], vec![fixture.indexes[2]]),
        (
            "several-indexes",
            fixture.projects[0],
            vec![
                fixture.indexes[0],
                fixture.indexes[UNPUBLISHED],
                fixture.indexes[3],
            ],
        ),
    ] {
        assert_eq!(
            browser_indexes(&fixture, project).await?,
            expected,
            "{name}"
        );
        let opened = open_console(&fixture, project, name)?;
        assert_eq!(opened.indexes, expected, "{name}");
        assert_eq!(
            opened
                .screen
                .contains("Not searched: combined4 (folder setup is not finished)."),
            name == "several-indexes",
            "{}",
            opened.screen
        );
    }

    let refusal = open_console(&fixture, empty, "empty")
        .err()
        .context("empty project opened")?;
    // The console wraps the sentence at its width.
    let refusal = format!("{refusal:#}");
    let refusal = refusal.split_whitespace().collect::<Vec<_>>().join(" ");
    ensure!(
        refusal.contains(
            "Empty project has no indexes. In AIRK Management, open this project in Projects and select Add an index."
        ),
        "{refusal}"
    );
    Ok(())
}
