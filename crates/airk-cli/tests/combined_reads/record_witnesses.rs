// SPDX-License-Identifier: Apache-2.0
//! Privacy parity through the native Records and exact detail transports.

use super::super::{
    AgentParitySession, Ctl, Fixture, McpSession, http, pipe, record_cli_envelope,
    record_mcp_envelope, record_session_envelope, record_session_invoke,
    surface_closure::{browser, browser_read, capture_record_console},
    workbench_policy,
};
use airk_core::{
    combined_reads::{MemberPublication, PublicationVector},
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, IndexId, QueryProjectId, SourceRootId},
    service_http::EndpointDescriptor,
    workbench_records::{
        Action, ActivityState, CaseWitness, Client, ExcerptState, Gap, GapKind, McpOutcome,
        McpReadWitness, McpRefusal, Observation, RECORD_SCHEMA, RecordBody, RecordDraft,
        SourceLocator, Status, TrailDraft, TrailEvent, Witness, WitnessKind, WitnessReference,
        WorkbenchId, payload_digest,
    },
};
use airk_service::workbench_records::{RecordScope, WriteResult, bind};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

fn id(value: u8) -> WorkbenchId {
    Incarnation::from_bytes([value; 16]).try_into().unwrap()
}

fn locator(index: IndexId, slot: u8) -> Result<SourceLocator> {
    Ok(SourceLocator {
        index_id: index,
        source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([50 + slot; 16])),
        publication: "airk-r1:55555555555555555555555555555555:1:5555555555555555555555555555555555555555555555555555555555555555".parse()?,
        source_relative_path: "api/policy.md".into(),
        content_sha256: Some(Sha256Digest::from_bytes([slot + 1; 32])),
        lines: None,
    })
}

fn trail_draft(event_id: WorkbenchId, index: IndexId, now: u64, event: Observation) -> TrailDraft {
    TrailDraft {
        id: event_id,
        index_id: index,
        session_id: event_id,
        turn_id: None,
        observed_at_ms: now,
        witness: Witness {
            kind: WitnessKind::WorkbenchHost,
            client: None,
            observation_id: Some(event_id),
        },
        status: Status::Observed,
        publication: None,
        gaps: vec![Gap {
            kind: GapKind::RevisionUnavailable,
            count: None,
        }],
        event,
    }
}

fn seed_records(fixture: &Fixture, source: &SourceLocator) -> Result<()> {
    let index = source.index_id;
    let repo = bind(&fixture.control)?;
    let scope = RecordScope::new(index, [source.source_root_id]);
    let now = repo.read_snapshot(|snapshot| Ok(snapshot.now_ms))?;
    assert!(matches!(
        repo.append(&scope, trail_draft(id(30), index, now, Observation::Gap))?,
        WriteResult::Accepted(_)
    ));
    let foreign = locator(fixture.indexes[2], 2)?;
    let mut outside = trail_draft(
        id(60),
        index,
        now,
        Observation::FileAction {
            action: Action::Read,
            source: foreign.clone(),
        },
    );
    outside.publication = Some(foreign.publication);
    assert!(matches!(
        repo.append_project_event(&scope, outside, |source| {
            ensure!(source == &foreign, "unexpected foreign fixture source");
            Ok(())
        })?,
        WriteResult::Accepted(_)
    ));
    // Only the readable ordinary target belongs in the projection. The
    // dangling reference and unadmitted locator also exercise refusal paths.
    let witnesses = vec![
        WitnessReference { event_id: id(30) },
        WitnessReference { event_id: id(31) },
        WitnessReference { event_id: id(60) },
    ];
    for (key, body) in [
        (
            10,
            RecordBody::Activity {
                session_id: id(30),
                through_sequence: 1,
                state: ActivityState::Observed,
                witnesses: witnesses.clone(),
            },
        ),
        (
            11,
            RecordBody::SelectedEvidence {
                source: source.clone(),
                excerpt: Some("Retained evidence for the page budget. ".repeat(49)),
                excerpt_state: ExcerptState::EditedExcerpt,
                witnesses,
            },
        ),
    ] {
        assert!(matches!(
            repo.save_record(
                &scope,
                RecordDraft {
                    id: id(key),
                    index_id: index,
                    body
                }
            )?,
            WriteResult::Accepted(_)
        ));
    }
    Ok(())
}

fn insert_private_witnesses(
    fixture: &Fixture,
    project: QueryProjectId,
    sources: &[SourceLocator; 2],
    scope_identity: Sha256Digest,
    revision: CatalogRevision,
) -> Result<()> {
    let [primary, secondary] = sources;
    let index = primary.index_id;
    let repo = bind(&fixture.control)?;
    let scope = RecordScope::new(index, [primary.source_root_id]);
    let now = repo.read_snapshot(|snapshot| Ok(snapshot.now_ms))?;
    let template = TrailEvent::decode(
        include_str!("../../../airk-core/tests/fixtures/workbench_records/case-witness-v2.jsonl")
            .trim()
            .as_bytes(),
    )?;
    let Observation::CaseWitness(template) = template.event else {
        anyhow::bail!("expected a retained case fixture");
    };
    let mut case = template.selection();
    case.fixture = primary.clone();
    case.project_id = project;
    case.build.source_root_id = primary.source_root_id;
    let case = CaseWitness::new(
        id(32),
        case,
        template.output.content_sha256,
        template
            .assertions
            .each_ref()
            .map(|assertion| assertion.outcome),
    )?;
    let mut draft = trail_draft(id(32), index, now, Observation::CaseWitness(Box::new(case)));
    draft.publication = Some(primary.publication);
    draft.gaps.clear();
    assert!(matches!(
        repo.append_case(&scope, draft)?,
        WriteResult::Accepted(_)
    ));

    // With both records laid out on one 4 KiB page, even an otherwise
    // invisible private witness list would push records over the page bound.
    for key in 33..=55 {
        let mut members = vec![MemberPublication::observed(index, None)];
        let (outcome, citations) = match key {
            33 => (McpOutcome::Completed, vec![primary.clone()]),
            34 => {
                members.push(MemberPublication::observed(secondary.index_id, None));
                (McpOutcome::Completed, sources.to_vec())
            }
            _ => (
                McpOutcome::Refused {
                    reason: McpRefusal::ReadRefused,
                },
                vec![],
            ),
        };
        let read = McpReadWitness {
            tool: "read_work".into(),
            arguments_sha256: Sha256Digest::from_bytes([1; 32]),
            scope_identity,
            catalog_revision: revision,
            publications: PublicationVector {
                authority: scope_identity,
                observed_from_unix_ms: now,
                observed_to_unix_ms: now,
                members,
            },
            result_sha256: Sha256Digest::from_bytes([2; 32]),
            citations,
            outcome: Some(outcome),
        };
        let mut draft = trail_draft(id(key), index, now, Observation::McpRead(Box::new(read)));
        draft.turn_id = Some(id(57));
        draft.witness.client = Some(Client::ClaudeCode);
        assert!(matches!(
            repo.append_project_event(&scope, draft, |source| {
                ensure!(
                    sources.contains(source),
                    "unexpected private fixture source"
                );
                Ok(())
            })?,
            WriteResult::Accepted(_)
        ));
    }

    // Saved records are immutable in production. For the before/after test,
    // change only the reference arrays and keep the same records and clocks.
    let records = repo.read_snapshot(|snapshot| {
        [10, 11]
            .map(|key| {
                snapshot
                    .retained_record(&scope, id(key))?
                    .context("saved fixture record")
            })
            .into_iter()
            .collect::<Result<Vec<_>>>()
    })?;
    let mut db = Connection::open(fixture.control.join("workbench-records/records.sqlite3"))?;
    let tx = db.transaction()?;
    for mut record in records {
        let (RecordBody::Activity { witnesses, .. }
        | RecordBody::SelectedEvidence { witnesses, .. }) = &mut record.body
        else {
            anyhow::bail!("unexpected witness fixture class");
        };
        witnesses.extend((32..=55).map(|key| WitnessReference { event_id: id(key) }));
        let bytes = serde_json::to_vec(&record)?;
        let digest = payload_digest(RECORD_SCHEMA, &bytes);
        assert_eq!(
            tx.execute(
                "UPDATE wb_record SET payload_json=?1,payload_sha256=?2 WHERE index_id=?3 AND id=?4",
                params![bytes, digest.as_bytes().as_slice(), index.to_string(), record.id.to_string()],
            )?,
            1
        );
    }
    tx.commit()?;
    Ok(())
}

struct Reads<'a> {
    fixture: &'a Fixture,
    project: QueryProjectId,
    indexes: [IndexId; 2],
    endpoint: &'a EndpointDescriptor,
    selection: Value,
}

impl Reads<'_> {
    async fn capture(
        &self,
        i2: &mut AgentParitySession,
        detail_i2: &mut AgentParitySession,
        lane: &str,
    ) -> Result<Vec<Value>> {
        let project = self.project.to_string();
        let index = self.indexes[0].to_string();
        let cli = |argv: &[&str]| {
            let output = Ctl::new()
                .arg("--service-runtime-dir")
                .arg(&self.fixture.control)
                .args(argv)
                .output()?;
            record_cli_envelope(output, 0)
        };
        let argv = [
            "records",
            "list",
            "--project",
            &project,
            "--limit",
            "3",
            "--max-bytes",
            "4096",
            "--output=json",
        ];
        let owner = cli(&argv)?;
        let window = record_session_envelope(&record_session_invoke(i2, &argv, 0)?)?;
        let console = capture_record_console(
            self.fixture,
            self.project,
            &self.indexes,
            "/records --limit 3 --max-bytes 4096",
            lane,
            None,
        )?;
        assert_eq!(owner, window);
        assert_eq!(owner, console);

        let titles = browser_read(
            self.fixture,
            self.endpoint,
            self.project,
            &self.selection,
            "read_work",
            &json!({"view":"project_list","project_id":self.project,"limit":3,"max_bytes":4096}),
        )
        .await?;
        let owner_page = &owner["structuredContent"]["result"];
        let title_page = &titles["result"];
        for (page, disclosure) in [(owner_page, "full_text"), (title_page, "titles_only")] {
            assert_eq!(page["disclosure"], disclosure);
            assert_eq!(page["next_cursor"], Value::Null);
            assert_eq!(
                page["records"]
                    .as_array()
                    .context("two visible records")?
                    .len(),
                2
            );
        }
        let expected_witnesses = json!([{"event_id":id(30)}]);
        let mut packets = vec![owner.clone(), window, console, titles.clone()];
        for (offset, (key, class, cli_class)) in [
            (10, "activity", "activity"),
            (11, "selected_evidence", "selected-evidence"),
        ]
        .into_iter()
        .enumerate()
        {
            let reference = json!({"class": class, "id": id(key)});
            let read_owner = &owner_page["records"][offset];
            let read_titles = &title_page["records"][offset];
            for row in [read_owner, read_titles] {
                assert_eq!(row["status"], "found");
                assert_eq!(row["ref"], reference);
                assert_eq!(row["index_id"], json!(self.indexes[0]));
            }
            assert_eq!(read_titles["record"]["full_text"], Value::Null);
            assert_eq!(
                read_owner["record"]["full_text"]["body"]["witnesses"],
                expected_witnesses
            );

            let key = id(key).to_string();
            let detail_argv = [
                "records",
                "show",
                cli_class,
                &key,
                "--index",
                &index,
                "--project",
                &project,
                "--output=json",
            ];
            let owner_detail = cli(&detail_argv)?;
            let window_detail =
                record_session_envelope(&record_session_invoke(detail_i2, &detail_argv, 0)?)?;
            let browser_detail = browser(
                self.fixture,
                self.endpoint,
                self.project,
                "workbench.record.details",
                json!({"index_id": self.indexes[0], "ref": reference}),
            )
            .await?;
            assert_eq!(owner_detail, window_detail);
            assert_eq!(browser_detail, owner_detail["structuredContent"]);
            assert_eq!(browser_detail["result"]["record"], read_owner["record"]);
            packets.extend([owner_detail, window_detail, browser_detail]);
        }
        Ok(packets)
    }

    async fn capture_mcp(&self, mcp: &mut McpSession, mut request_id: u64) -> Result<Vec<Value>> {
        assert_eq!(
            workbench_policy(self.fixture, None).await?["full_text"],
            false
        );
        let mut read = |args: &Value| {
            let result = record_mcp_envelope(mcp, request_id, args);
            request_id += 1;
            result
        };
        let mut packets = Vec::new();
        for (disclosure, full_text) in [("titles_only", false), ("full_text", true)] {
            if full_text {
                assert_eq!(
                    workbench_policy(self.fixture, Some(true)).await?["full_text"],
                    true
                );
            }
            let envelope = read(&json!({
                "view":"list","project_id":self.project,"limit":3,"max_bytes":4096
            }))?;
            let result = &envelope["structuredContent"];
            assert_eq!(result["schema"], "airk.workbench.read-work-list/1");
            let page = &result["result"];
            assert_eq!(page["project_id"], json!(self.project));
            assert_eq!(page["index_id"], json!(self.indexes[0]));
            assert_eq!(page["disclosure"], disclosure);
            assert_eq!(page["next_cursor"], Value::Null);
            let records = page["records"].as_array().context("MCP record list")?;
            assert_eq!(records.len(), 2);

            for (row, (key, class, title)) in records.iter().zip([
                (10, "activity", "Activity"),
                (11, "selected_evidence", "Selected evidence"),
            ]) {
                let reference = json!({"class":class,"id":id(key)});
                assert_eq!(row["status"], "found");
                assert_eq!(row["ref"], reference);
                let detail = read(&json!({"view":"detail","ref":reference,"max_bytes":4096}))?;
                let result = &detail["structuredContent"];
                assert_eq!(result["schema"], "airk.workbench.read-work/1");
                let page = &result["result"];
                assert_eq!(page["status"], "found");
                assert_eq!(page["ref"], reference);
                assert_eq!(page["view"], "detail");
                assert_eq!(page["disclosure"], disclosure);
                assert_eq!(page["references"], json!([]));
                assert_eq!(page["next_cursor"], Value::Null);

                for record in [&row["record"], &page["record"]] {
                    assert_eq!(record["title"], title);
                    if full_text {
                        let body = &record["full_text"]["body"];
                        assert_eq!(body["class"], class);
                        assert_eq!(body["witnesses"], json!([{"event_id":id(30)}]));
                    } else {
                        assert_eq!(record["full_text"], Value::Null);
                    }
                }
                packets.push(detail);
            }
            packets.push(envelope);
        }
        assert_eq!(
            workbench_policy(self.fixture, Some(false)).await?["full_text"],
            false
        );
        Ok(packets)
    }
}

#[tokio::test]
async fn record_witnesses_cannot_change_list_or_exact_detail_across_transports() -> Result<()> {
    let fixture = Fixture::with_agent_code(true, false)?;
    let project = fixture.projects[0];
    let indexes = [fixture.indexes[0], fixture.indexes[1]];
    // Both members have whole-root admission. An ordinary trail event is
    // directly readable here while case and MCP witnesses stay private.
    for index in indexes {
        assert_eq!(
            Connection::open(fixture.control.join("service-1.4.sqlite3"))?.execute(
                "UPDATE project_index_scopes SET path='' WHERE project_id=?1 AND index_id=?2",
                params![project.to_string(), index.to_string()],
            )?,
            1
        );
    }
    let sources = [locator(indexes[0], 0)?, locator(indexes[1], 1)?];
    seed_records(&fixture, &sources[0]).context("seed ordinary witness and saved records")?;
    let _service = fixture.start().await?;
    let clock = pipe::clock(&fixture.control).await?;
    let selection = json!({"namespace":clock.namespace,"expected_catalog_revision":clock.revision,
        "project_ids":[project],"index_ids":indexes});
    let mut i2 = AgentParitySession::start(&fixture)?;
    let granted = i2.call(json!({"scope_select":{"selection":selection}}))?;
    assert_eq!(granted["status"], "scope", "{granted}");
    let mut detail_i2 = AgentParitySession::start(&fixture)?;
    let mut detail_scope = selection.clone();
    detail_scope["index_ids"] = json!([indexes[0]]);
    let granted_detail = detail_i2.call(json!({"scope_select":{"selection":detail_scope}}))?;
    assert_eq!(granted_detail["status"], "scope", "{granted_detail}");
    let mut mcp = McpSession::start_scope(&fixture, http::Scope::indexes([indexes[0]]))?;
    let endpoint = mcp.transport.endpoint.clone();
    let reads = Reads {
        fixture: &fixture,
        project,
        indexes,
        endpoint: &endpoint,
        selection,
    };
    let before = reads
        .capture(&mut i2, &mut detail_i2, "witness-records-before.jsonl")
        .await
        .context("read before inserting private witnesses")?;
    let before_mcp = reads
        .capture_mcp(&mut mcp, 100)
        .await
        .context("read MCP before inserting private witnesses")?;
    insert_private_witnesses(
        &fixture,
        project,
        &sources,
        serde_json::from_value(granted["scope_identity"].clone())?,
        clock.revision,
    )
    .context("insert private case and MCP witness targets and references")?;
    let after = reads
        .capture(&mut i2, &mut detail_i2, "witness-records-after.jsonl")
        .await
        .context("read after inserting private witnesses")?;
    assert_eq!(before, after);
    let after_mcp = reads
        .capture_mcp(&mut mcp, 200)
        .await
        .context("read MCP after inserting private witnesses")?;
    assert_eq!(before_mcp, after_mcp);
    Ok(())
}
