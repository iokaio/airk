// SPDX-License-Identifier: Apache-2.0
//! The members of a group stay readable without a saved default folder.
use super::super::*;

const UNFINISHED: usize = 4;
const UNPUBLISHED: usize = 1;

/// The members of a group, from the public group read.
async fn members(fixture: &Fixture, group: QueryProjectId) -> Result<Vec<IndexId>> {
    let id = group.to_string();
    let shown = public(fixture, &["group", "show", &id, "--json"]).await?;
    common::ctl::data(&shown)?["members"]
        .as_array()
        .context("group members")?
        .iter()
        .map(|member| Ok(serde_json::from_value(member["index_id"].clone())?))
        .collect()
}

/// Add one folder and put it in a new group, as a person does.
async fn add_survey(fixture: &Fixture) -> Result<(QueryProjectId, IndexId)> {
    let source = fixture.owner.path().join("survey");
    let data = fixture.owner.path().join("survey-data");
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    fs::write(source.join("notes.md"), "# boundaryneedle survey\n")?;
    let root = source.to_str().context("folder path")?;
    let added = reviewed(
        fixture,
        &[
            "folder",
            "add",
            root,
            "--storage",
            data.to_str().context("storage path")?,
            "--name",
            "Survey",
            "--watch",
            "off",
        ],
    )
    .await?;
    let index: IndexId = serde_json::from_value(added["receipt"]["index_id"].clone())?;
    let folder = index.to_string();
    reviewed(
        fixture,
        &["group", "create", "Survey group", "--member", &folder],
    )
    .await?;
    let connection = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
    let group: String = connection.query_row(
        "SELECT id FROM query_projects WHERE name='Survey group'",
        [],
        |row| row.get(0),
    )?;
    Ok((group.parse()?, index))
}

#[tokio::test]
async fn group_members_are_readable_without_saved_defaults() -> Result<()> {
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
    let (survey, survey_index) = add_survey(&fixture).await?;

    for (name, project, expected) in [
        ("added", survey, vec![survey_index]),
        ("one-index", fixture.projects[2], vec![fixture.indexes[2]]),
        (
            "several-indexes",
            fixture.projects[0],
            vec![
                fixture.indexes[0],
                fixture.indexes[UNPUBLISHED],
                fixture.indexes[3],
                fixture.indexes[UNFINISHED],
            ],
        ),
    ] {
        assert_eq!(members(&fixture, project).await?, expected, "{name}");
    }
    assert!(members(&fixture, empty).await?.is_empty());
    Ok(())
}
