// SPDX-License-Identifier: Apache-2.0
//! Native reads of the review fixture, whose service and catalog the test owns.
use super::super::*;
use common::i4_fixture::I4Fixture;

#[tokio::test]
async fn window_code_search_preserves_the_review_fixture_citation() -> Result<()> {
    let (install, fixture) = review_fixture()?;
    let service = install.start()?;
    let outcome = async {
        let project = fixture.projects[2].to_string();
        let reply = common::native::owner_evidence(&fixture.control, &project,
            json!({"op":"search","input":{"query":"wb_probe","kind":"definition","detail":true,"limit":32}}),
            None,None).await?.map_err(|error| anyhow::anyhow!("review fixture search refused: {error:?}"))?;
        let value = serde_json::to_value(&reply)?;
        assert_eq!(value["status"]["coverage"], "complete");
        let rows = value["result"]["output"]["results"].as_array().context("review fixture results")?;
        let [row] = rows.as_slice() else { anyhow::bail!("expected one definition: {rows:?}") };
        assert_eq!(row["at"], place(&fixture,2,"api/probe.rs"));
        assert_eq!(row["citation"]["location"], json!({"Lines":{"start":2,"end":2}}));
        assert_eq!(row["text"], "pub fn wb_probe() -> i32 { 20 }");
        Ok::<_, anyhow::Error>(())
    }
    .await;
    service.shutdown()?;
    outcome
}

fn review_fixture() -> Result<(I4Fixture, Fixture)> {
    let client = std::env::var_os("AIRK_TEST_I4_AIRKCTL").context("select the matching CLI")?;
    let mut install =
        I4Fixture::prepare(&std::env::temp_dir().canonicalize()?, Path::new(&client))?;
    let fixture = Fixture::prepare_topology(
        RuntimeTopology {
            dedicated_is_indexed: true,
            count: 3,
            removed_last_parent: None,
            shared: false,
            same_source_aliases: false,
            agent_code: true,
        },
        Some((&install.airk, &install.control)),
    )?;
    install.set_source_git_owner(fixture.owner.path());
    Connection::open(install.control.join("service-1.4.sqlite3"))?.execute(
        "INSERT INTO project_default_indexes VALUES(?1,?2)",
        params![
            fixture.projects[2].to_string(),
            fixture.indexes[2].to_string()
        ],
    )?;
    Ok((install, fixture))
}

#[tokio::test]
async fn clipped_citation_ranges_follow_the_returned_text() -> Result<()> {
    let (install, fixture) = review_fixture()?;
    let registration = &fixture.registrations[2];
    let source = Path::new(&registration.root);
    let lines = (1..=320)
        .map(|ordinal| {
            format!("// Retained clause {ordinal:03} requires an independent citation range.\n")
        })
        .collect::<String>();
    let name = "citation-budget.rs";
    fs::write(source.join(name), &lines)?;
    let kernel = airk_kernel::Kernel::open_service_collection(
        source,
        Some(PathBuf::from(&registration.data_root)),
        &registration.collection,
    )?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    drop(kernel);

    let service = install.start()?;
    let outcome = async {
        let group = fixture.projects[2].to_string();
        let method = ControlMethod::EvidenceRead {request:Box::new(serde_json::from_value(json!({
            "base":{"kind":"named","name":group},
            "operation":{"op":"read","input":{"path":name,"lines":{"start":1,"end":320}}},
            "limits":{"max_bytes":16384},
            "usage_client":"unknown",
            "read_attempt":crate::common::registry::read_attempt(Instant::now() + airk_core::read_attempt::DOCUMENT_READ_BUDGET)?,
        }))?)};
        let ControlResponse::EvidenceRead {reply} = crate::common::registry::request(&fixture.control, method).await? else {
            anyhow::bail!("bounded lines were refused");
        };
        let value = serde_json::to_value(&reply.result)?;
        let read = &value["output"];
        let text = read["text"].as_str().context("returned lines")?;
        assert!(lines.starts_with(text) && text.len() < lines.trim_end().len());
        assert_eq!(read["truncated"], true);
        let end = text.lines().count();
        assert!(end > 1 && end < 320,"reported slice has {end} lines");
        assert_eq!(read["lines"], json!({"start":1,"end":end}));
        assert_eq!(read["citation"]["location"], json!({"Lines":{"start":1,"end":end}}));
        assert_eq!(read["citation"]["at"], place(&fixture,2,name));
        assert!(serde_json::to_vec(&reply)?.len() <= 16384);
        Ok::<_, anyhow::Error>(())
    }
    .await;
    let cleanup = service.shutdown();
    outcome.and(cleanup)
}
