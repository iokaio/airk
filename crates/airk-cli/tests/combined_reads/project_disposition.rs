// SPDX-License-Identifier: Apache-2.0
//! One mixed-index save through the project browser, native CLI and framed editor.
use super::super::*;
use crate::common::i4_fixture::I4Fixture;

#[test]
fn project_disposition_returns_the_same_receipt_on_three_transports() -> Result<()> {
    with_project(|fixture| common::block_on(compare(fixture)))
}

#[test]
fn multi_index_recording_preserves_scoped_witnesses_on_three_transports() -> Result<()> {
    with_project(|fixture| common::block_on(compare_trail(fixture)))
}

#[test]
fn workbench_transfer_v3_on_project_admin_and_owner_routes() -> Result<()> {
    with_project(|fixture| common::block_on(transfer_records(fixture)))
}

async fn transfer_records(fixture: &Fixture) -> Result<()> {
    let project = fixture.projects[0];
    let selected = [fixture.indexes[0], fixture.indexes[1], fixture.indexes[3]];
    let clock = pipe::clock(&fixture.control).await?;
    let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
        "project_ids":[project],"index_ids":selected});
    let mut narrow = selection.clone();
    narrow["index_ids"] = json!([selected[0]]);
    let session = McpSession::start_scope(fixture, http::Scope::indexes([selected[0]]))?;
    let endpoint = &session.transport.endpoint;
    let note = Incarnation::from_bytes([76; 16]);
    let evidence = published_evidence(fixture, [0, 1, 3]).await?;
    let saved = surface_closure::browser(
        fixture,
        endpoint,
        project,
        "workbench.record.disposition",
        json!({"id":note,"index_id":selected[0],"selection":selection,"request":{
            "action":"save","disposition":"hold_sign_off","author":"Fixture reviewer",
            "text":"The foreign evidence must not cross the narrowed export.",
            "evidence":evidence}}),
    )
    .await?;
    assert_eq!(saved["status"], "saved");

    let raw_owner = |selection: &Value, request: Value| -> Result<std::process::Output> {
        Ok(Ctl::new().without_installation()
            .arg("--service-runtime-dir").arg(&fixture.control)
            .args(["records", "owner", "--output", "json"])
            .input(json!({"action":"project_transfer","scope":{"project":project,"selection":selection},
                "request":request}).to_string()).output()?)
    };
    let owner = |selection: &Value, request: Value| -> Result<Value> {
        let raw = raw_owner(selection, request)?;
        ensure!(
            raw.status.success(),
            "owner: {}",
            String::from_utf8_lossy(&raw.stderr)
        );
        Ok(serde_json::from_slice(&raw.stdout)?)
    };

    let grant = surface_closure::browser(
        fixture,
        endpoint,
        project,
        "workbench.scope",
        narrow.clone(),
    )
    .await?;
    let scope_identity = &grant["selection"]["scope_identity"];
    ensure!(scope_identity.is_string(), "missing Admin scope identity");
    let browser_preview = surface_closure::browser_read(
        fixture,
        endpoint,
        project,
        &narrow,
        "workbench_records_preview",
        &json!({"class":"review_note","scope_identity":scope_identity}),
    )
    .await?;
    let preview = &browser_preview["items"][0];
    assert_eq!(preview["id"], json!(note));
    let browser_export = surface_closure::browser_read(
        fixture, endpoint, project, &narrow, "workbench_record_export",
        &json!({"class":"review_note","scope_identity":scope_identity,"id":note,"index_id":selected[0],
            "kind":"record","snapshot":preview["snapshot"]}),
    ).await?;
    let bytes = browser_export["bundle"]
        .as_str()
        .context("Admin portable record")?;
    let partial = airk_core::workbench_records::transfer::Bundle::decode(bytes.as_bytes())?;
    assert_eq!(partial.omissions().len(), 1);
    assert!(partial.items().next().is_none());
    let omissions = serde_json::to_value(partial.omissions())?;
    assert_eq!(
        omissions[0]["citations"][1],
        json!({"ordinal":1,"reason":"outside_scope"})
    );
    assert_eq!(
        omissions[0]["citations"][2],
        json!({"ordinal":2,"reason":"outside_scope"})
    );
    for projection in [browser_preview.to_string(), browser_export.to_string()] {
        assert!(!projection.contains("The foreign evidence must not cross the narrowed export."));
        for foreign in &evidence[1..] {
            assert!(!projection.contains(foreign["locator"]["source_root_id"].as_str().unwrap()));
            assert!(!projection.contains(foreign["locator"]["publication"].as_str().unwrap()));
        }
    }

    let scoped_path = fixture.owner.path().join("record-transfer-partial.json");
    let scoped_receipt = owner(
        &narrow,
        json!({"operation":"export","classes":["review_note"],"output":scoped_path}),
    )?;
    let scoped_file = std::fs::read_to_string(&scoped_path)?;
    let scoped_bundle =
        airk_core::workbench_records::transfer::Bundle::decode(scoped_file.as_bytes())?;
    assert_eq!(serde_json::to_value(scoped_bundle.omissions())?, omissions);
    assert_eq!(scoped_receipt["manifest"]["omissions"], omissions);
    assert_eq!(scoped_receipt["outside_scope_count"], 1);

    fixture_pause(fixture, 1, false).await?;
    let path = Path::new(&fixture.registrations[1].root).join("api/policy.md");
    let mut changed = std::fs::read(&path)?;
    changed.extend_from_slice(b"\nThis fixture changed after the citation was saved.\n");
    std::fs::write(&path, changed)?;
    super::management_evidence::publish_job(
        fixture,
        1,
        airk_core::service::JobKind::Index,
        [93; 16],
    )
    .await?;
    fixture_pause(fixture, 1, true).await?;
    let current = published_evidence(fixture, [0, 1, 3]).await?;
    assert_ne!(
        current[1]["locator"]["publication"],
        evidence[1]["locator"]["publication"]
    );

    let full_preview = owner(
        &selection,
        json!({"operation":"preview_export","class":"review_note"}),
    )?;
    let snapshot = &full_preview["items"][0]["snapshot"];
    let single_request = |output: &Path| {
        json!({
            "operation":"export","classes":["review_note"],"output":output,
            "record":{"id":note,"index_id":selected[0],"class":"review_note","kind":"record","snapshot":snapshot},
        })
    };
    let refused_path = fixture.owner.path().join("record-transfer-refused.json");
    let refused = raw_owner(&narrow, single_request(&refused_path))?;
    assert!(!refused.status.success());
    assert!(!refused_path.exists());
    let error = String::from_utf8(refused.stderr)?;
    assert!(error.contains("preview_changed"), "{error}");
    for projection in [&scoped_file, &scoped_receipt.to_string(), &error] {
        assert!(!projection.contains("The foreign evidence must not cross the narrowed export."));
        for foreign in &evidence[1..] {
            assert!(!projection.contains(foreign["locator"]["source_root_id"].as_str().unwrap()));
            assert!(!projection.contains(foreign["locator"]["publication"].as_str().unwrap()));
        }
    }
    let single_path = fixture.owner.path().join("record-transfer-single.json");
    owner(&selection, single_request(&single_path))?;
    let single =
        airk_core::workbench_records::transfer::Bundle::decode(&std::fs::read(&single_path)?)?;

    let export_path = fixture.owner.path().join("record-transfer-v3.json");
    let export = owner(
        &selection,
        json!({"operation":"export","classes":["review_note"],"output":export_path}),
    )?;
    assert_eq!(export["status"], "exported");
    let bundle =
        airk_core::workbench_records::transfer::Bundle::decode(&std::fs::read(&export_path)?)?;
    assert_eq!(bundle.items().count(), 1);
    let (exported, facts) = bundle.items().next().unwrap();
    assert_eq!(facts.locators.len(), 3);
    assert_eq!(
        json!(facts.locators[1].publication),
        evidence[1]["locator"]["publication"]
    );
    assert_eq!(
        json!(facts.locators[1].content_sha256),
        evidence[1]["locator"]["content_sha256"]
    );
    assert_eq!(single.items().next().unwrap().0.bytes()?, exported.bytes()?);
    let review_request =
        json!({"operation":"preview_import","input":export_path,"classes":["review_note"]});
    let review = owner(&selection, review_request.clone())?;
    assert_eq!(
        review["plan"]["citation_resolutions"][0]["citations"][1]["resolution"],
        json!({"status":"unresolved","source_reason":"hash_mismatch"})
    );
    let rejected = raw_owner(
        &narrow,
        json!({"operation":"apply_import","input":export_path,"review":review["review"]}),
    )?;
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("preview_changed"));
    let partial_review = owner(&narrow, review_request)?;
    let citations = partial_review
        .pointer("/plan/citation_resolutions/0/citations")
        .and_then(Value::as_array)
        .context("target citations")?;
    assert_eq!(citations.len(), 3);
    assert_eq!(citations[0]["resolution"]["status"], "exact_revision");
    for citation in &citations[1..] {
        assert_eq!(
            citation["resolution"],
            json!({"status":"unresolved","source_reason":"index_unavailable_in_scope"})
        );
    }
    let apply =
        json!({"operation":"apply_import","input":export_path,"review":partial_review["review"]});
    assert_eq!(
        owner(&narrow, apply.clone())?["result"]["items"][0]["outcome"],
        "imported"
    );
    assert_eq!(
        owner(&narrow, apply)?["result"]["items"][0]["outcome"],
        "already_imported"
    );

    let key = exported.key();
    let reopened = owner(&narrow, json!({"operation":"reopen_import","key":key}))?;
    assert_eq!(reopened["status"], "found");
    assert_eq!(reopened["result"]["locators"], json!(citations));
    let legacy_mapping = Ctl::new()
        .without_installation()
        .arg("--service-runtime-dir")
        .arg(&fixture.control)
        .args(["records", "owner", "--output", "json"])
        .input(
            json!({"action":"reopen_import","key":key,"mapping":{
                "scope":{"index_id":selected[0],"roots":[]},"roots":[]
            }})
            .to_string(),
        )
        .output()?;
    assert!(!legacy_mapping.status.success());
    let refusal = String::from_utf8(legacy_mapping.stderr)?;
    assert!(
        refusal.contains("destination_project_required"),
        "{refusal}"
    );
    assert!(!refusal.contains("The foreign evidence must not cross the narrowed export."));
    retained_workspace_change(fixture, endpoint, project, &selection, &narrow, &owner).await
}

#[test]
fn retires_reviewed_setup_indexes_after_record_transfer_and_removal() -> Result<()> {
    with_project(|fixture| common::block_on(retire_after_transfer(fixture)))
}

async fn library(fixture: &Fixture, args: &[&str]) -> Result<Value> {
    let (code, stdout, stderr) = airkctl_full(fixture, args).await?;
    ensure!(code == 0, "CLI {args:?} refused: {stdout} / {stderr}");
    Ok(serde_json::from_str(&stdout)?)
}

async fn setup_transfer_index(
    fixture: &Fixture,
    name: &str,
) -> Result<airk_core::catalog_setup::IndexSetupReceipt> {
    let source = fixture.owner.path().join(name);
    let data = fixture.owner.path().join(format!("{name}-data"));
    fs::create_dir(&source)?;
    fs::create_dir(&data)?;
    fs::write(source.join("policy.md"), "# Isolated retention fixture")?;
    use airk_core::{catalog_setup::IndexSetupDraft, service::ControlResponse};
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    let (code, stdout, stderr) = airkctl_full(
        fixture,
        &[
            "library",
            "setup",
            "--name",
            name,
            "--root",
            source.to_str().context("fixture root")?,
            "--data-dir",
            data.to_str().context("fixture data")?,
            "--index-collection",
            name,
            "--apply",
            "--output",
            "json",
        ],
    )
    .await?;
    let response: Value = serde_json::from_str(&stdout)
        .with_context(|| format!("setup reply: {stdout} / {stderr}"))?;
    let draft: IndexSetupDraft = serde_json::from_value(response["draft"]["draft"].clone())
        .with_context(|| format!("setup draft: {response}"))?;
    let outcome: ControlResponse = serde_json::from_value(response["outcome"].clone())
        .with_context(|| format!("setup outcome: {response} / {stderr}"))?;
    let outcome = if code == 0 {
        outcome
    } else {
        ensure!(
            common::registry::unknown(&outcome)
                || matches!(&outcome, ControlResponse::CatalogOutcomeUnknown { code, .. }
                    if code == "catalog_index_setup_outcome_unknown"),
            "setup refused: {response} / {stderr}"
        );
        common::registry::settle_index_setup_reply(
            &fixture.control,
            draft.clone(),
            &outcome,
            deadline,
        )
        .await?
    };
    let ControlResponse::CatalogIndexSetupApplied { receipt } = outcome else {
        anyhow::bail!("setup did not apply: {response} / {stderr}");
    };
    receipt.validate()?;
    assert_eq!(receipt.request, draft.request);
    assert_eq!(receipt.stage, airk_core::catalog_setup::SetupStage::Ready);
    Ok(receipt)
}

async fn retire_after_transfer(fixture: &Fixture) -> Result<()> {
    use airk_core::{
        catalog_fences::FenceObservation,
        catalog_management::{CatalogEntity, CatalogItem, CatalogPreview},
        catalog_source_draft::{SourceMutationDraftSelection, SourceMutationSelection},
        service::RequestKey,
        workbench_records::transfer::Bundle,
    };

    let names = [
        "editor-fixture-00112233445566778899aabbccddeeff",
        "editor-fixture-ffeeddccbbaa99887766554433221100",
    ];
    let first = setup_transfer_index(fixture, names[0]).await?;
    let second = setup_transfer_index(fixture, names[1]).await?;
    let ids = [first.index_id, second.index_id];
    let bindings = [
        first.request.registration.binding,
        second.request.registration.binding,
    ];
    let set_name = "Private transfer set";
    let created = library(
        fixture,
        &[
            "library",
            "set-create",
            "--name",
            set_name,
            "--index",
            &ids[0].to_string(),
            "--index",
            &ids[1].to_string(),
            "--yes",
            "--output",
            "json",
        ],
    )
    .await?;
    let project: QueryProjectId =
        serde_json::from_value(created["steps"][0]["preview"]["operation"]["id"].clone())?;
    let clock = pipe::clock(&fixture.control).await?;
    let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,"project_ids":[project],"index_ids":ids});
    let mut narrow = selection.clone();
    narrow["index_ids"] = json!([ids[0]]);
    let session = McpSession::start_scope(fixture, http::Scope::indexes([fixture.indexes[0]]))?;
    let endpoint = &session.transport.endpoint;
    let mut evidence = Vec::new();
    let mut changes = super::fixture_changes::FixtureChanges::watch(&fixture.control)?;
    let deadline = Instant::now() + Duration::from_secs(90);
    for (position, setup) in [first, second].iter().enumerate() {
        let path = "policy.md";
        let read = loop {
            let response = workbench_cli(
                fixture,
                Some(&setup.index_id.to_string()),
                "airk_file_info",
                &json!({"path":path}),
            )
            .await;
            if let Ok(response) = &response {
                let info = response
                    .get("content")
                    .filter(|item| item.is_object())
                    .unwrap_or(response);
                if info["content_hash"].is_string() {
                    break info.clone();
                }
            }
            changes
                .changed(deadline)
                .await
                .with_context(|| format!("waiting for setup publication: {response:?}"))?;
        };
        let publication = read
            .pointer("/read/publication/token")
            .or(read.pointer("/publication/token"))
            .context("setup file publication")?;
        evidence.push(json!({"id":Incarnation::from_bytes([105 + position as u8;16]),"locator":{
            "index_id":setup.index_id,"source_root_id":setup.source_ids[0],"publication":publication,
            "source_relative_path":path,"content_sha256":read["content_hash"],"lines":null}}));
    }

    let saved = surface_closure::browser(
        fixture,
        endpoint,
        project,
        "workbench.record.disposition",
        json!({"id":Incarnation::from_bytes([101;16]),"index_id":ids[0],"selection":selection,
               "request":{"action":"save","disposition":"hold_sign_off","author":"Fixture reviewer",
                          "text":"Review both isolated fixture sources.","evidence":evidence}}),
    )
    .await?;
    assert_eq!(saved["status"], "saved", "{saved}");

    let owner = |request: Value| -> Result<Value> {
        let response = Ctl::new()
            .without_installation()
            .arg("--service-runtime-dir")
            .arg(&fixture.control)
            .args(["records", "owner", "--output", "json"])
            .input(request.to_string())
            .output()?;
        ensure!(
            response.status.success(),
            "Records owner: {}",
            String::from_utf8_lossy(&response.stderr)
        );
        Ok(serde_json::from_slice(&response.stdout)?)
    };
    let transfer = |scope: &Value, request: Value| {
        owner(
            json!({"action":"project_transfer","scope":{"project":project,"selection":scope},"request":request}),
        )
    };
    let archive = fixture.owner.path().join("retirement-transfer.json");
    let exported = transfer(
        &selection,
        json!({"operation":"export","classes":["review_note"],"output":archive}),
    )?;
    assert_eq!(exported["status"], "exported");
    let bundle = Bundle::decode(&fs::read(&archive)?)?;
    let (item, facts) = bundle.items().next().context("transferred review note")?;
    assert_eq!(facts.locators.len(), 2);
    let review = transfer(
        &narrow,
        json!({"operation":"preview_import","classes":["review_note"],"input":archive}),
    )?;
    let applied = transfer(
        &narrow,
        json!({"operation":"apply_import","input":archive,"review":review["review"]}),
    )?;
    assert_eq!(applied["result"]["items"][0]["outcome"], "imported");
    assert_eq!(
        owner(json!({"action":"remove_import","key":item.key()}))?["status"],
        "removed"
    );
    assert_eq!(
        transfer(
            &narrow,
            json!({"operation":"reopen_import","key":item.key()})
        )?["status"],
        "missing"
    );
    assert_eq!(
        pipe::clock(&fixture.control).await?.revision,
        clock.revision
    );

    library(
        fixture,
        &[
            "library",
            "set-delete",
            "--set",
            &project.to_string(),
            "--confirm",
            set_name,
            "--yes",
            "--output",
            "json",
        ],
    )
    .await?;
    delete_generated_transfer_set(fixture, ids[0], names[0]).await?;
    let mut reader = ServiceRegistry::open(&fixture.control, clock.namespace)?;
    let (_, previous_epoch) = reader.saved_request_epoch()?;
    let before = reader.catalog_detail(&CatalogEntity::Index { id: ids[0] }, None)?;
    assert!(matches!(before.item, Some(CatalogItem::Index(row)) if !row.tombstone));

    let (exit, stdout, stderr) = airkctl_full(
        fixture,
        &[
            "library",
            "retire",
            "--index",
            &ids[0].to_string(),
            "--yes",
            "--confirm",
            names[0],
            "--output",
            "json",
        ],
    )
    .await?;
    let cli: Value = serde_json::from_str(&stdout)
        .with_context(|| format!("CLI retirement ({exit}): {stdout} / {stderr}"))?;
    let reviewed: CatalogPreview = serde_json::from_value(cli["steps"][0]["preview"].clone())
        .with_context(|| format!("CLI retirement preview ({exit}): {cli} / {stderr}"))?;
    let outcome: ControlResponse = serde_json::from_value(cli["steps"][1].clone())?;
    let (caller, key) = match outcome {
        ControlResponse::CatalogApplied { receipt, .. } if exit == 0 => {
            (receipt.caller, receipt.key)
        }
        ControlResponse::CatalogOutcomeUnknown {
            caller,
            key,
            request_digest,
            ..
        } if request_digest == reviewed.request_digest => (caller, key),
        _ => anyhow::bail!("CLI retirement ({exit}): {cli} / {stderr}"),
    };
    let deadline = Instant::now() + Duration::from_secs(90);
    while !reader.project_was_removed(bindings[0])? {
        changes
            .changed(deadline)
            .await
            .context("waiting for CLI retirement cleanup")?;
    }
    let Some(FenceObservation::Applied(fenced)) = reader.catalog_fence_observation(caller, &key)?
    else {
        anyhow::bail!("CLI retirement lacked an applied fence for its original request");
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

    delete_generated_transfer_set(fixture, ids[1], names[1]).await?;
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

    let (status, draft) = surface_closure::browser_exchange(
        fixture, endpoint, None, "catalog.source_draft",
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
    let (status, applied) = surface_closure::browser_exchange(
        fixture,
        endpoint,
        None,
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
            surface_closure::browser_exchange(
                fixture,
                endpoint,
                None,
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

async fn delete_generated_transfer_set(fixture: &Fixture, id: IndexId, name: &str) -> Result<()> {
    use airk_core::catalog_management::{
        CatalogItem, CatalogKind, CatalogPageRequest, MAX_PAGE_BYTES,
    };

    let mut registry =
        airk_store::service::registry::ServiceRegistry::open_saved(&fixture.control)?;
    let page = registry.catalog_page(&CatalogPageRequest {
        kind: CatalogKind::Memberships,
        index_id: Some(id),
        project_id: None,
        after: None,
        expected_catalog_revision: None,
        limit: 8,
        max_bytes: MAX_PAGE_BYTES,
    })?;
    drop(registry);
    let [CatalogItem::Membership(set)] = page.items.as_slice() else {
        anyhow::bail!("expected the generated set: {:?}", page.items);
    };
    library(
        fixture,
        &[
            "library",
            "set-delete",
            "--set",
            &set.project_id.to_string(),
            "--confirm",
            name,
            "--yes",
            "--output",
            "json",
        ],
    )
    .await?;
    Ok(())
}

async fn retained_workspace_change(
    fixture: &Fixture,
    endpoint: &airk_core::service_http::EndpointDescriptor,
    project: QueryProjectId,
    selection: &Value,
    narrow: &Value,
    owner: &impl Fn(&Value, Value) -> Result<Value>,
) -> Result<()> {
    use airk_core::workbench_records::{Observation, TrailDraft, TrailEvent, transfer::Bundle};
    use airk_service::workbench_records::{Lookup, RecordScope, WriteResult, bind};

    let retained =
        include_str!("../../../airk-core/tests/fixtures/workbench_records/trail-event-v6.jsonl");
    let template = TrailEvent::decode(
        retained
            .lines()
            .next()
            .context("retained witness")?
            .as_bytes(),
    )?;
    let index = fixture.indexes[1];
    let root = SourceRootId::from_identity(Incarnation::from_bytes([51; 16]));
    let store = bind(&fixture.control)?;
    let scope = RecordScope::new(index, [root]);
    let Observation::WorkspaceChange(mut change) = template.event else {
        anyhow::bail!("expected a retained workspace change")
    };
    // Place the retained observation at this fixture's admitted index, root and path.
    change.source_root_id = root;
    change.path = "api/policy.md".into();
    let event = Observation::WorkspaceChange(change);
    let id = template.id;
    let saved = store.append(
        &scope,
        TrailDraft {
            id,
            index_id: index,
            session_id: template.session_id,
            turn_id: template.turn_id,
            observed_at_ms: template.observed_at_ms,
            witness: template.witness,
            status: template.status,
            publication: template.publication,
            gaps: template.gaps,
            event: event.clone(),
        },
    )?;
    assert!(matches!(saved, WriteResult::Accepted(_)));
    let Lookup::Found(reopened) = store.read_event(&scope, id)? else {
        anyhow::bail!("stored workspace witness was unavailable")
    };
    assert_eq!(reopened.event, event);
    let grant = surface_closure::browser(
        fixture,
        endpoint,
        project,
        "workbench.scope",
        selection.clone(),
    )
    .await?;
    let identity = &grant["selection"]["scope_identity"];
    let preview = surface_closure::browser_read(
        fixture,
        endpoint,
        project,
        selection,
        "workbench_records_preview",
        &json!({"class":"activity","scope_identity":identity}),
    )
    .await?;
    let rows = preview["items"]
        .as_array()
        .context("project activity preview")?;
    let witness = rows
        .iter()
        .find(|r| r["id"] == json!(id))
        .context("workspace change in project export preview")?;
    let key = json!({"id":id,"index_id":index,"kind":"trail_event","class":"activity","snapshot":witness["snapshot"]});
    let mut browser_request = key.clone();
    browser_request["scope_identity"] = identity.clone();
    let reply = surface_closure::browser_read(
        fixture,
        endpoint,
        project,
        selection,
        "workbench_record_export",
        &browser_request,
    )
    .await?;
    let browser_bundle = Bundle::decode(
        reply["bundle"]
            .as_str()
            .context("browser workspace witness bundle")?
            .as_bytes(),
    )?;
    let output = fixture.owner.path().join("record-workspace-change.json");
    owner(
        selection,
        json!({"operation":"export","classes":["activity"],"output":output,"record":key}),
    )?;
    let file_bundle = Bundle::decode(&std::fs::read(output)?)?;
    assert_eq!(file_bundle.items().count(), 1);
    let (item, _) = file_bundle.items().next().unwrap();
    assert_eq!(
        item.bytes()?,
        browser_bundle
            .items()
            .next()
            .context("browser exported witness")?
            .0
            .bytes()?
    );
    let wire: Value = serde_json::from_str(item.payload().get())?;
    assert_eq!(wire["event"]["kind"], "workspace_change");
    assert_eq!(wire["event"]["path"], "api/policy.md");
    assert_eq!(wire["event"]["lines"], json!({"added":2,"removed":1}));
    assert_eq!(wire["event"]["before_sha256"], "aa".repeat(32));
    assert_eq!(wire["event"]["after_sha256"], "bb".repeat(32));
    assert!(wire["event"]["root_scope"].is_string());
    assert!(wire["event"].get("source_root_id").is_none());
    let outside = owner(
        narrow,
        json!({"operation":"preview_export","class":"activity"}),
    )?;
    let rows = outside["items"]
        .as_array()
        .context("narrow activity preview")?;
    assert!(rows.iter().all(|r| r["id"] != json!(id)));
    Ok(())
}

fn with_project(run: fn(&Fixture) -> Result<()>) -> Result<()> {
    with_project_setup(|_| Ok(()), run)
}

fn with_project_setup(
    prepare: fn(&Fixture) -> Result<()>,
    run: fn(&Fixture) -> Result<()>,
) -> Result<()> {
    let cli =
        std::env::var_os("AIRK_TEST_I4_AIRKCTL").context("select the built CLI for isolated I4")?;
    with_project_image(Path::new(&cli), prepare, run)
}

pub(super) fn with_project_image(
    image: &Path,
    prepare: fn(&Fixture) -> Result<()>,
    run: impl FnOnce(&Fixture) -> Result<()>,
) -> Result<()> {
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
    prepare(&fixture)?;
    let service = install.start()?;
    let result = run(&fixture);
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
    let evidence = published_evidence(f, indices).await?;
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
    let cli = |draft: &Value| -> Result<Value> {
        let raw = Ctl::new()
            .without_installation()
            .arg("--service-runtime-dir")
            .arg(&f.control)
            .args(["records", "owner", "--output", "json"])
            .input(
                json!({"action":"project_disposition","project":project,"request":draft})
                    .to_string(),
            )
            .output()?;
        ensure!(
            raw.status.success(),
            "CLI: {}",
            String::from_utf8_lossy(&raw.stderr)
        );
        Ok(serde_json::from_slice(&raw.stdout)?)
    };
    assert_eq!(cli(&input)?, browser);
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
    assert_eq!(
        editor.call(json!({"scope_select":{"selection":input["selection"]}}))?["status"],
        "scope"
    );
    let mut wrong_hash = evidence[0].clone();
    wrong_hash["locator"]["content_sha256"] = json!("ab".repeat(32));
    let mut sensitive_excerpt = evidence[0].clone();
    sensitive_excerpt["excerpt"] = json!("password = a-test-sentinel");
    for (byte, mut citation, code) in [
        (96, wrong_hash, "workbench_disposition_snapshot_mismatch"),
        (97, sensitive_excerpt, "workbench_records_request_failed"),
    ] {
        let id = Incarnation::from_bytes([byte; 16]);
        let mut refused = input.clone();
        refused["id"] = json!(id);
        citation["id"] = json!(Incarnation::from_bytes([byte + 20; 16]));
        refused["request"]["evidence"] = json!([citation]);
        let denied = surface_closure::browser(
            f,
            &endpoint,
            project,
            "workbench.record.disposition",
            refused.clone(),
        )
        .await
        .unwrap_err();
        assert!(denied.to_string().contains(code), "{denied:#}");
        let native =
            editor.call(json!({"project_disposition":{"project":project,"request":refused}}))?;
        assert_eq!(native["code"], code, "{native}");
        refused["request"] = json!({"action":"reopen"});
        let reopened = surface_closure::browser(
            f,
            &endpoint,
            project,
            "workbench.record.disposition",
            refused,
        )
        .await?;
        assert_eq!(reopened["status"], "missing", "{reopened}");
    }
    fixture_pause(f, 1, false).await?;
    let path = Path::new(&f.registrations[1].root).join("api/policy.md");
    let bytes = std::fs::read(&path)?;
    let mut changed = bytes.clone();
    changed.extend_from_slice(b"\nNew revision after selection.\n");
    std::fs::write(&path, changed)?;
    super::management_evidence::publish_job(f, 1, airk_core::service::JobKind::Index, [92; 16])
        .await?;
    fixture_pause(f, 1, true).await?;
    let current = published_evidence(f, indices).await?;
    assert_ne!(
        current[1]["locator"]["publication"],
        evidence[1]["locator"]["publication"]
    );

    let mut snapshot = input.clone();
    snapshot["id"] = json!(Incarnation::from_bytes([76; 16]));
    let mut saved_evidence = evidence.clone();
    for (ordinal, citation) in saved_evidence.iter_mut().enumerate() {
        citation["id"] = json!(Incarnation::from_bytes([100 + ordinal as u8; 16]));
        assert!(
            evidence
                .iter()
                .all(|original| original["id"] != citation["id"])
        );
    }
    let excerpt = "Retained café excerpt.\n";
    saved_evidence[1]["excerpt"] = json!(excerpt);
    snapshot["request"]["evidence"] = json!(saved_evidence);
    let saved = surface_closure::browser(
        f,
        &endpoint,
        project,
        "workbench.record.disposition",
        snapshot.clone(),
    )
    .await
    .context("save the recorded evidence after publishing its replacement")?;
    assert_eq!(saved["status"], "saved");
    assert_eq!(saved["evidence"][1]["locator"], evidence[1]["locator"]);
    assert_eq!(cli(&snapshot)?, saved);
    assert_eq!(
        editor.call(json!({"scope_select":{"selection":snapshot["selection"]}}))?["status"],
        "scope"
    );
    assert_eq!(
        editor.call(json!({"project_disposition":{"project":project,"request":snapshot}}))?["result"],
        saved
    );
    snapshot["request"] = json!({"action":"reopen"});
    let summary = surface_closure::browser(
        f,
        &endpoint,
        project,
        "workbench.record.disposition",
        snapshot.clone(),
    )
    .await?;
    let cited = summary["citations"]
        .as_array()
        .context("citations")?
        .iter()
        .find(|cite| cite["id"] == saved_evidence[1]["id"])
        .context("saved member citation")?;
    assert_eq!(cited["snapshot_status"], "changed", "{cited}");
    snapshot["request"] = json!({"action":"read_detail","record_id":saved_evidence[1]["id"]});
    let opened = surface_closure::browser(
        f,
        &endpoint,
        project,
        "workbench.record.disposition",
        snapshot.clone(),
    )
    .await?;
    assert_eq!(opened["excerpt"], excerpt);
    assert_eq!(opened["snapshot_status"], "changed");
    assert_eq!(opened["locator"], evidence[1]["locator"]);
    assert_eq!(cli(&snapshot)?, opened);
    assert_eq!(
        editor.call(json!({"project_disposition":{"project":project,"request":snapshot}}))?["result"],
        opened
    );
    std::fs::write(path, bytes)?;
    Ok(())
}

async fn published_evidence(f: &Fixture, indices: [usize; 3]) -> Result<Vec<Value>> {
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
    Ok(evidence)
}

async fn compare_trail(f: &Fixture) -> Result<()> {
    use airk_core::workbench_records::{Action, Client, Observation, SourceLocator, WorkbenchId};
    use airk_service::workbench_records::binding::{
        HostObservation, Origin, Registry, TurnBinding,
    };
    let positions = [0, 1, 3];
    let selected = positions.map(|n| f.indexes[n]);
    let project = f.projects[0];
    let clock = pipe::clock(&f.control).await?;
    let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,"project_ids":[project],"index_ids":selected});
    let sources: Vec<SourceLocator> = published_evidence(f, positions)
        .await?
        .into_iter()
        .map(|item| serde_json::from_value(item["locator"].clone()))
        .collect::<serde_json::Result<_>>()?;
    let id = |value| WorkbenchId::try_from(Incarnation::from_bytes([value; 16])).unwrap();
    let instance = Incarnation::from_bytes([20; 16]);
    let registry = Registry::new(instance, &f.control)?;
    let owner = sources[0].index_id;
    let handle = registry.register_fixture(
        TurnBinding {
            service_instance: instance,
            owner: Incarnation::from_bytes([21; 16]),
            conversation: id(22),
            click: id(23),
            process_owner: Incarnation::from_bytes([24; 16]),
            scope: Sha256Digest::from_bytes([25; 32]),
            index: owner,
            roots: [sources[0].source_root_id].into(),
            other_indexes: sources[1..]
                .iter()
                .map(|source| (source.index_id, [source.source_root_id].into()))
                .collect(),
            write_folder_outside_project: true,
            write_root: None,
            cwd: f.owner.path().canonicalize()?,
            client: Client::ClaudeCode,
            expected_vendor_session: None,
        },
        || true,
    )?;
    for (n, source) in sources.iter().enumerate() {
        registry.append_host(
            handle,
            HostObservation {
                id: id(n as u8 + 28),
                at_ms: 100 + n as u64,
                publication: Some(source.publication),
                gaps: vec![],
                event: Observation::FileAction {
                    action: Action::Read,
                    source: source.clone(),
                },
                origin: Origin::Host,
                execution: None,
            },
        )?;
    }
    let native = McpSession::start_scope(f, http::Scope::indexes([owner]))?;
    let endpoint = native.transport.endpoint.clone();
    let query = json!({"recording_index":owner,"session":handle.session(),"capture":"outline"});
    let full =
        surface_closure::browser_read(f, &endpoint, project, &selection, "trail_query", &query)
            .await?;
    let page = &full["result"];
    assert_eq!(page["write_folder_outside_project"], true, "{page}");
    let locators: Vec<_> = page["events"]
        .as_array()
        .context("events")?
        .iter()
        .filter_map(|row| row.pointer("/row/event/source"))
        .cloned()
        .collect();
    assert_eq!(
        locators,
        serde_json::to_value(&sources)?.as_array().unwrap().clone()
    );
    let mut editor = AgentParitySession::start(f)?;
    assert_eq!(
        editor.call(json!({"scope_select":{"selection":selection}}))?["status"],
        "scope"
    );
    assert_eq!(workbench_session(&mut editor, "trail_query", &query)?, full);
    let args = query.to_string();
    let indices = selected.map(|id| id.to_string());
    let (code, out, err) = airkctl_full(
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
    assert_eq!(code, 0, "{err}");
    assert_eq!(body(&serde_json::from_str(&out)?)?, full);
    let mut narrow = selection.clone();
    narrow["index_ids"] = json!([selected[0], selected[2]]);
    let hidden =
        surface_closure::browser_read(f, &endpoint, project, &narrow, "trail_query", &query)
            .await?;
    let page = &hidden["result"];
    assert_eq!(
        page["unavailable"],
        json!([{"sequence":3,"turn_id":id(23),"reason":"out_of_scope"}])
    );
    assert!(
        !hidden
            .to_string()
            .contains(&sources[1].source_root_id.to_string())
    );
    let forged = json!({"session":id(90),"recording_index":owner,"capture":"outline"});
    let miss =
        surface_closure::browser_read(f, &endpoint, project, &narrow, "trail_query", &forged)
            .await?;
    assert_eq!(miss["result"]["status"], "no_session");
    assert!(miss["result"]["events"].as_array().unwrap().is_empty());
    let foreign =
        json!({"session":handle.session(),"recording_index":selected[1],"capture":"outline"});
    let refusal =
        surface_closure::browser_read(f, &endpoint, project, &narrow, "trail_query", &foreign)
            .await
            .unwrap_err();
    assert!(
        refusal.to_string().contains("scoped_read_unavailable"),
        "{refusal:#}"
    );
    Ok(())
}

#[test]
fn disabled_root_refuses_an_explicit_recording_owner_on_open_and_direct_index_reads() -> Result<()>
{
    with_project_setup(
        |f| {
            let db = Connection::open(f.control.join("service-1.4.sqlite3"))?;
            assert_eq!(
                db.execute(
                    "UPDATE index_sources SET enabled=0 WHERE index_id=?1",
                    [f.indexes[0].to_string()]
                )?,
                1
            );
            Ok(())
        },
        |f| common::block_on(disabled_recording_owner(f)),
    )
}

async fn disabled_recording_owner(f: &Fixture) -> Result<()> {
    let index = f.indexes[0];
    let query = json!({"recording_index":index,"capture":"outline"});
    let index_arg = index.to_string();
    let args = query.to_string();
    let (code, out, err) = airkctl_full(
        f,
        &[
            "tools",
            "call",
            "trail_query",
            "--index",
            &index_arg,
            "--output",
            "json",
            "--args",
            &args,
        ],
    )
    .await?;
    assert_ne!(code, 0, "{out}");
    let error: Value = serde_json::from_str(&err)?;
    assert_eq!(error["code"], "scoped_read_unavailable", "{error}");

    let mut editor = AgentParitySession::start(f)?;
    let clock = pipe::clock(&f.control).await?;
    let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,"project_ids":[],"index_ids":[index]});
    let granted = editor.call(json!({"scope_select":{"selection":selection}}))?;
    assert_eq!(granted["status"], "scope", "{granted}");
    let refused = editor.call(
        json!({"invoke":{"argv":["tools","call","trail_query","--args",args],"deadline_ms":15000}}),
    )?;
    assert_eq!(refused["class"], "refused", "{refused}");
    assert_eq!(refused["exit_code"], 1);
    assert_eq!(refused["stdout"], "");
    assert_eq!(
        refused["stderr"].as_str().map(str::trim),
        Some("airk: scoped_read_unavailable")
    );
    Ok(())
}
