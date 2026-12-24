// SPDX-License-Identifier: Apache-2.0
//! Reviewed folder removal and purge on the CLI and Admin routes.
use super::super::*;
use crate::common::i4_fixture::I4Fixture;

#[test]
fn reviewed_cli_and_admin_retirement_preserve_sources_and_retired_records() -> Result<()> {
    let cli =
        std::env::var_os("AIRK_TEST_I4_AIRKCTL").context("select the built CLI for isolated I4")?;
    with_project_image(Path::new(&cli), |fixture| {
        common::block_on(retire_reviewed_folders(fixture))
    })
}

async fn setup_retirement_index(
    fixture: &Fixture,
    name: &str,
) -> Result<airk_core::catalog_setup::IndexSetupReceipt> {
    let source = fixture.owner.path().join(name);
    let data = fixture.owner.path().join(format!("{name}-data"));
    fs::create_dir(&source)?;
    assert!(!data.try_exists()?);
    fs::write(source.join("policy.md"), "# Isolated retention fixture")?;
    let added = reviewed(
        fixture,
        &[
            "folder",
            "add",
            source.to_str().context("fixture root")?,
            "--name",
            name,
            "--storage",
            data.to_str().context("fixture data")?,
        ],
    )
    .await?;
    let receipt: airk_core::catalog_setup::IndexSetupReceipt =
        serde_json::from_value(added["receipt"].clone())?;
    receipt.validate()?;
    assert_eq!(receipt.stage, airk_core::catalog_setup::SetupStage::Ready);
    assert!(
        data.is_dir(),
        "reviewed setup did not create the selected storage"
    );
    Ok(receipt)
}

async fn retire_reviewed_folders(fixture: &Fixture) -> Result<()> {
    use airk_core::{
        catalog_fences::FenceObservation,
        catalog_management::{CatalogEntity, CatalogItem, CatalogPreview},
        catalog_source_draft::{SourceMutationDraftSelection, SourceMutationSelection},
        service::RequestKey,
    };

    let names = [
        "editor-fixture-00112233445566778899aabbccddeeff",
        "editor-fixture-ffeeddccbbaa99887766554433221100",
    ];
    let first = setup_retirement_index(fixture, names[0]).await?;
    let second = setup_retirement_index(fixture, names[1]).await?;
    let ids = [first.index_id, second.index_id];
    let bindings = [
        first.request.registration.binding,
        second.request.registration.binding,
    ];
    let set_name = "Private retirement group";
    let created = reviewed(
        fixture,
        &[
            "group",
            "create",
            set_name,
            "--member",
            &ids[0].to_string(),
            "--member",
            &ids[1].to_string(),
        ],
    )
    .await?;
    assert!(created["receipt"].is_object(), "{created}");
    let shown = common::ctl::data(&public(fixture, &["group", "show", set_name, "--json"]).await?)?;
    let project: QueryProjectId = serde_json::from_value(shown["group"]["id"].clone())?;
    let clock = pipe::clock(&fixture.control).await?;
    let session = McpSession::start_scope(fixture, http::Scope::indexes([fixture.indexes[0]]))?;
    let endpoint = &session.transport.endpoint;
    let mut changes = super::fixture_changes::FixtureChanges::watch(&fixture.control)?;

    removed(
        fixture,
        &["group", "remove", &project.to_string()],
        set_name,
    )
    .await?;
    let mut reader = ServiceRegistry::open(&fixture.control, clock.namespace)?;
    let (_, previous_epoch) = reader.saved_request_epoch()?;
    let before = reader.catalog_detail(&CatalogEntity::Index { id: ids[0] }, None)?;
    assert!(matches!(before.item, Some(CatalogItem::Index(row)) if !row.tombstone));

    // The removal is accepted under one saved request. Its outcome can still be
    // settling, so the receipt is read again after the purge finished.
    let folder = ids[0].to_string();
    let retire = ["folder", "remove", &folder];
    let preview = [&retire[..], &["--preview", "--json"]].concat();
    let preview = common::ctl::data(&public(fixture, &preview).await?)?;
    assert_eq!(preview["confirm"], names[0], "{preview}");
    let reviewed: CatalogPreview = serde_json::from_value(preview["preview"].clone())?;
    let request = preview["request_id"]
        .as_str()
        .context("removal request ID")?;
    let confirmed = ["--apply", request, "--confirm", names[0], "--json"];
    let applied = public(fixture, &[&retire[..], &confirmed].concat()).await?;
    ensure!(
        matches!(applied.status.code(), Some(0 | 6)),
        "folder removal: {applied:?}"
    );
    let deadline = Instant::now() + Duration::from_secs(90);
    // The removal keeps the stored index until its own reviewed purge.
    loop {
        let row = reader.catalog_detail(&CatalogEntity::Index { id: ids[0] }, None)?;
        if let Some(CatalogItem::Index(row)) = row.item
            && row.tombstone
        {
            assert_eq!(
                row.index_data,
                Some(airk_core::index_catalog::RemovedIndexData::Retained)
            );
            break;
        }
        changes
            .changed(deadline)
            .await
            .context("waiting for the folder removal")?;
    }
    assert!(!reader.project_was_removed(bindings[0])?);
    removed(fixture, &["index", "purge", "--in", &folder], names[0]).await?;
    while !reader.project_was_removed(bindings[0])? {
        changes
            .changed(deadline)
            .await
            .context("waiting for folder removal cleanup")?;
    }
    let saved = public(fixture, &["doctor", "--request", request, "--json"]).await?;
    let receipt = common::ctl::data(&saved)?["request"]["receipt"].take();
    let caller: Incarnation = serde_json::from_value(receipt["caller"].clone())?;
    let key: RequestKey = serde_json::from_value(receipt["key"].clone())?;
    let Some(FenceObservation::Applied(fenced)) = reader.catalog_fence_observation(caller, &key)?
    else {
        anyhow::bail!("the folder removal lacked an applied fence for its original request");
    };
    fenced.validate()?;
    assert_eq!(fenced.metadata.request_digest, reviewed.request_digest);
    assert_eq!(fenced.metadata.catalog_revision, reviewed.next_revision);
    let after = reader.catalog_detail(&CatalogEntity::Index { id: ids[0] }, None)?;
    assert!(after.revision > before.revision);
    assert!(
        after.item.is_none()
            || matches!(after.item, Some(CatalogItem::Index(row)) if row.tombstone)
    );

    let revision = pipe::clock(&fixture.control).await?.revision;
    let (namespace, epoch) = reader.saved_request_epoch()?;
    assert!(epoch > previous_epoch);
    let draft = airk_catalog_control::catalog_source_change_control::draft(
        &mut reader,
        &fixture.control,
        &SourceMutationDraftSelection {
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([102; 16]),
            },
            expected_catalog_revision: revision,
            index_id: ids[1],
            change: SourceMutationSelection::RetireIndex,
        },
    )?;
    draft.validate()?;

    let (status, draft) = surface_closure::service_exchange(
        fixture, endpoint, "catalog.source_draft",
        json!({"catalog_source_mutation_draft":{"selection":{
            "expected_catalog_revision":revision,"index_id":ids[1],"change":{"operation":"retire_index"}}}}),
    ).await?;
    ensure!(
        status == 200 && draft["ok"] == true && draft["review"].is_string(),
        "I3 retirement review: {draft}"
    );
    let reviewed = &draft["result"]["draft"];
    let request_digest = reviewed["preview"]["request_digest"]
        .as_str()
        .context("I3 retirement request digest")?;
    use common::catalog_receipts::{Review, State};
    let review = Review::catalog(
        &reviewed["preview"],
        &reviewed["request"],
        &reviewed["preview_digest"],
    );
    let next_revision = reviewed["preview"]["next_revision"]
        .as_u64()
        .context("I3 retirement next revision")?;
    let (status, applied) = surface_closure::service_exchange(
        fixture,
        endpoint,
        "catalog.apply",
        json!({"review":draft["review"],"confirm_text":names[1],"method":{"catalog_apply":{
            "request":reviewed["request"],"preview_digest":reviewed["preview_digest"]}}}),
    )
    .await?;
    if status == 200 && applied["result"]["status"] == "catalog_applied" {
        assert_eq!(
            applied["result"]["receipt"]["request_digest"],
            request_digest
        );
    } else {
        ensure!(review.recover(&applied)?, "I3 retirement: {applied}");
    }
    // The worker fence can outlive the Apply reply. Observe its original
    // I3 review token without submitting another mutation.
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut last = String::new();
    let result = loop {
        ensure!(
            Instant::now() < deadline,
            "I3 retirement did not settle: {applied}; last receipt read: {last}"
        );
        let observed = tokio::time::timeout_at(
            deadline.into(),
            surface_closure::service_exchange(
                fixture,
                endpoint,
                "catalog.receipt",
                json!({"review":draft["review"],"method":{"catalog_receipt":{}}}),
            ),
        )
        .await;
        match observed {
            Ok(Ok((status, observed))) => match review.state(status.as_u16(), &observed)? {
                State::Applied => break observed["result"].clone(),
                State::Unprepared => {
                    anyhow::bail!("I3 retirement was not prepared: {applied} / {observed}")
                }
                State::Pending => last = observed.to_string(),
            },
            Ok(Err(error)) => last = format!("{error:#}"),
            Err(_) => {
                anyhow::bail!("I3 retirement did not settle: {applied}; last receipt read: {last}")
            }
        }
        tokio::time::sleep_until(
            (Instant::now() + Duration::from_millis(25))
                .min(deadline)
                .into(),
        )
        .await;
    };
    assert_eq!(result["receipt"]["request_digest"], request_digest);
    assert_eq!(result["receipt"]["catalog_revision"], next_revision);
    for (position, id) in ids.into_iter().enumerate() {
        let detail = reader.catalog_detail(&CatalogEntity::Index { id }, None)?;
        if detail.item.is_none() {
            assert!(reader.project_was_removed(bindings[position])?);
        } else {
            assert!(matches!(detail.item, Some(CatalogItem::Index(row)) if row.tombstone));
        }
        assert_eq!(
            fs::read(fixture.owner.path().join(names[position]).join("policy.md"))?,
            b"# Isolated retention fixture"
        );
    }
    Ok(())
}

fn with_project_image(image: &Path, run: impl FnOnce(&Fixture) -> Result<()>) -> Result<()> {
    let owner = source_fixture_owner()?;
    let mut install = I4Fixture::prepare(owner.path(), image)?;
    install.set_source_git_owner(owner.path());
    let fixture = Fixture::seed_catalog(
        FixtureSeed {
            owner,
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
    let records = fixture.control.join("workbench-records");
    fs::create_dir(&records)?;
    let database = records.join("records.sqlite3");
    let db = Connection::open(&database)?;
    db.execute_batch(
        "CREATE TABLE wb_format (singleton INTEGER PRIMARY KEY, version TEXT NOT NULL);
         INSERT INTO wb_format VALUES (1, 'airk.workbench.store/2');
         CREATE TABLE retained_fixture (body TEXT NOT NULL);
         INSERT INTO retained_fixture VALUES ('saved review evidence');",
    )?;
    drop(db);
    let sessions = fixture.control.join("agent-sessions.json");
    let trace = fixture.control.join("agent-trace.jsonl");
    fs::write(&sessions, b"{\"sessions\":[\"retained\"]}\n")?;
    fs::write(&trace, b"{\"text\":\"retained trace\"}\n")?;
    let saved = [&sessions, &trace, &database]
        .into_iter()
        .map(|path| Ok((path, fs::read(path)?)))
        .collect::<Result<Vec<_>>>()?;

    let mut service = install.start()?;
    let result = run(&fixture);
    service.stop_retaining_installation()?;

    let unchanged = (|| {
        for (path, bytes) in saved {
            assert_eq!(fs::read(path)?, bytes, "retired file changed: {path:?}");
        }
        let entries = fs::read_dir(&records)?
            .map(|entry| Ok(entry?.file_name()))
            .collect::<std::io::Result<Vec<_>>>()?;
        assert_eq!(entries, [std::ffi::OsString::from("records.sqlite3")]);
        Ok(())
    })();
    result.and(unchanged).and(service.shutdown())
}
