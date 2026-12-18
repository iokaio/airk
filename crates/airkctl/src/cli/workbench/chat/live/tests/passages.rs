// SPDX-License-Identifier: Apache-2.0
//! Exercise the normal console commands over an isolated I1 control endpoint.
use super::super::search_fixture::{INDEX, PROJECT, published_observation};
use super::*;
use airk_core::{
    identity::Sha256Digest,
    index_catalog::CatalogRevision,
    service::{
        ControlMethod, ControlRequest, ControlResponse, ToolSelection, WindowScopeSelection,
    },
    workbench_packet::{TurnOutcome, freeze_turn},
};
use airk_ipc::endpoint::{Listener, endpoint, prepare_root, read_message, write_message};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

struct PublishedSearchOutput {
    bytes: Vec<u8>,
    lines: Arc<AtomicUsize>,
}

impl Write for PublishedSearchOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bytes.extend_from_slice(bytes);
        self.lines.fetch_add(
            bytes.iter().filter(|&&byte| byte == b'\n').count(),
            Ordering::SeqCst,
        );
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Change {
    None,
    Scope,
    Publication,
    Unobserved,
    Unpublished,
}

fn scope_listing(change: Change, arguments: &serde_json::Map<String, Value>) -> Value {
    let selection = observation(change)["selection"].take();
    let root = "src_33333333333333333333333333333333";
    assert_eq!(arguments["view"], "indexes");
    assert_eq!(arguments["project_id"], PROJECT);
    assert_eq!(arguments["include_watch"], true);
    json!({"schema":"airk.query-scope/1","view":"indexes","scope_identity":"ad".repeat(32),
        "observed_unix_ms":7,"selection":selection,"items":[{"index_id":INDEX,"name":"Contracts","membership":{"membership":{
            "index_id":INDEX,"project_id":PROJECT,"revision":1,"scope":[{"source_root_id":root,"kind":"subtree","path":"api"}]}}}],"cursor":null})
}

fn observation(change: Change) -> Value {
    let generation = if matches!(change, Change::Publication) {
        2
    } else {
        1
    };
    let mut observed = published_observation(matches!(change, Change::Scope), generation);
    let member_state = match change {
        Change::Unobserved => "unobserved",
        Change::Unpublished => "unpublished",
        _ => return observed,
    };
    observed["publication_vector"]["members"][0] =
        json!({"index_id": INDEX, "state": member_state});
    observed
}

pub(super) fn preview_fixture() -> String {
    plain_preview_fixture(false)
}

pub(super) fn plain_preview_for_working_directory(path: &str) -> String {
    preview_with_working_directory(false, path)
}

fn plain_preview_fixture(with_evidence: bool) -> String {
    preview_with_working_directory(with_evidence, "Coastal Atlas")
}

fn preview_with_working_directory(with_evidence: bool, working_directory: &str) -> String {
    use airk_core::workbench_packet::{
        EvidenceDraft, HistoryChoice, HistoryDraft, HistoryEntry, HistoryRole, ScreenOperation,
        VisibleSkill,
    };

    let scope = search::SearchBinding::read(&observation(Change::None)).unwrap();
    let revision = Incarnation::from_bytes([14; 16]);
    let read_scope_id = scope.scope.selection.scope_identity;
    let mut evidence = Vec::new();
    if with_evidence {
        evidence.push(
            EvidenceDraft::screen(
                Incarnation::from_bytes([45; 16]),
                ScreenOperation::SessionMap,
                read_scope_id,
                "The exporter reads the settlement queue.".into(),
            )
            .unwrap(),
        );
        let mut removed = EvidenceDraft::screen(
            Incarnation::from_bytes([46; 16]),
            ScreenOperation::CoveringTests,
            read_scope_id,
            "The test reads a separate fixture.".into(),
        )
        .unwrap();
        removed.removed = true;
        evidence.push(removed);
    }
    let draft = TurnDraft {
        revision,
        read_scope_id,
        destination: "Fictional chat route".into(),
        prompt: "Explain how the settlement queue is updated.".into(),
        context_enabled: true,
        attachment_budget_bytes: None,
        history: vec![HistoryDraft {
            entry: HistoryEntry {
                role: HistoryRole::Assistant,
                text: "I found the payout worker.".into(),
            },
            choice: HistoryChoice::Keep,
        }],
        evidence,
        skill: Some(VisibleSkill {
            name: "Review changed code".into(),
            text: "Review the source before proposing a fix.".into(),
        }),
    };
    let result = freeze_turn(&draft, revision, Incarnation::from_bytes([38; 16]));
    assert!(matches!(result.outcome, TurnOutcome::Ready { .. }));
    let binding = WorkbenchAdmissionBinding {
        adapter_id: "codex".into(),
        adapter_version: "0.0.0-fixture".into(),
        executable: "fixture".into(),
        destination: draft.destination.clone(),
        working_directory: working_directory.into(),
        intended_write_folder: None,
        history: History::Fresh,
        effective_edit_mode: EditMode::ReadOnly,
        turn_kind: TurnKind::ReadOnly,
        permission_revision: None,
    };
    let mut stdin = Cursor::new([]);
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut streams = Io {
        read_attempt: None,
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window: None,
    };
    let mut cx = Context {
        output: Output::Text,
        io: &mut streams,
    };
    let root = tempfile::tempdir().unwrap();
    let cursor = WorkbenchTurnCursor {
        owner_id: Incarnation::from_bytes([1; 16]),
        conversation_id: Incarnation::from_bytes([2; 16]),
        click_id: Incarnation::from_bytes([3; 16]),
        sequence: 1,
    };
    let mut chat = console_with_active_turn(root.path(), &cursor, Incarnation::from_bytes([4; 16]));
    chat.draft = draft;
    render_preview(
        &mut cx,
        &result,
        &binding,
        WorkbenchBilling::Unknown,
        &scope,
        false,
        &chat,
    )
    .unwrap();
    assert!(stdout.is_empty());
    String::from_utf8(stderr).unwrap()
}

#[test]
fn plain_outgoing_preview_lists_named_inclusions_and_local_omissions() {
    let shown = plain_preview_fixture(true);
    assert!(shown.contains("Included evidence: 1 item.\nSession map · Included"));
    assert!(shown.contains("Local omissions: 1\nCovering tests · Removed locally"));
    assert!(!shown.contains(&"2d".repeat(16)) && !shown.contains(&"2e".repeat(16)));
}

#[test]
fn outgoing_preview_labels_scope_and_history_without_packet_identity() {
    let preview = preview_fixture();
    for label in [
        "Destination: Fictional chat route",
        "Working folder: Coastal Atlas",
        "Read index: Contracts",
        "Prompt\nExplain how the settlement queue is updated.",
        "Agent\nI found the payout worker.",
        "Skill: Review changed code",
        "Included evidence: 0 items.",
        "Use /send to confirm.",
    ] {
        assert!(preview.contains(label), "{label:?} missing in {preview}");
    }
    for technical in [
        INDEX.to_owned(),
        "26".repeat(16),
        "packet_id".into(),
        "sha256".into(),
        "{\"role\"".into(),
    ] {
        assert!(
            !preview.contains(&technical),
            "{technical:?} leaked into {preview}"
        );
    }
}

#[test]
fn unnamed_console_folders_have_distinct_scope_labels() {
    let mut body = observation(Change::None);
    let second = "idx_44444444444444444444444444444444";
    body["members"][0]
        .as_object_mut()
        .unwrap()
        .remove("index_name");
    let mut member = body["members"][0].clone();
    member["index_id"] = json!(second);
    body["members"].as_array_mut().unwrap().push(member);
    let mut publication = body["publication_vector"]["members"][0].clone();
    publication["index_id"] = json!(second);
    body["publication_vector"]["members"]
        .as_array_mut()
        .unwrap()
        .push(publication);
    body["selection"]["index_ids"]
        .as_array_mut()
        .unwrap()
        .push(json!(second));
    let scope = search::SearchBinding::read(&body).unwrap();
    assert_eq!(scope.name(INDEX.parse().unwrap()), "Folder 1");
    assert_eq!(scope.name(second.parse().unwrap()), "Folder 2");
    let coverage = scope.coverage();
    assert!(coverage.contains("Folder 1 · Indexed version 1"));
    assert!(coverage.contains("Folder 2 · Indexed version 1"));
    assert!(!coverage.contains("idx_"));
}

// Use the real window lease, selector encoding and normal I1 client. Only the
// service's publication and scope observations are controlled by this fixture.
async fn exercise(change: Change, command: &'static str) -> anyhow::Result<()> {
    exercise_observing_review(change, command, |_| {}).await
}

#[cfg(windows)]
pub(super) async fn decision_capture() -> Vec<(Panels, String)> {
    let panels = Arc::new(Mutex::new(Vec::new()));
    let captured = panels.clone();
    exercise_observing_review(Change::Publication, "/review confirm", move |chat| {
        captured
            .lock()
            .unwrap()
            .push((chat.decision.panels(None), chat.decision.status.clone()));
    })
    .await
    .unwrap();
    Arc::try_unwrap(panels).ok().unwrap().into_inner().unwrap()
}

async fn exercise_observing_review(
    change: Change,
    command: &'static str,
    observe_review: impl Fn(&Chat) + Send + 'static,
) -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let control = temp.path().join("no-service");
    prepare_root(&control)?;
    let mut listener = Listener::bind(&endpoint(&control, "control")?)?;
    let head = Arc::new(Mutex::new(Change::None));
    let live = head.clone();
    let ordinary_calls = Arc::new(Mutex::new(0));
    let refusal_calls = ordinary_calls.clone();
    let result_lines = Arc::new(AtomicUsize::new(0));
    let published = Arc::clone(&result_lines);
    let (done, mut finished) = tokio::sync::oneshot::channel::<()>();
    let serve = async move {
        let mut status_calls = 0;
        let mut held_status = None;
        loop {
            let mut stream = tokio::select! {
                _ = &mut finished => break,
                stream = listener.accept() => stream?,
            };
            let wait = Duration::from_secs(4);
            let request: ControlRequest = read_message(&mut stream, wait).await?.unwrap();
            if matches!(request.method, ControlMethod::HttpEndpoint)
                && command.starts_with("/catalog-preview")
            {
                assert_eq!(request.expected_instance, None);
            } else {
                assert_eq!(
                    request.expected_instance,
                    Some(Incarnation::from_bytes([1; 16]))
                );
            }
            let result = match request.method {
                ControlMethod::WorkbenchRecordsOwner {
                    request:
                        airk_core::workbench_records::transfer::owner::Request::ProjectDisposition {
                            project,
                            request,
                            window: Some(window),
                        },
                } if command == "/review confirm" => {
                    use airk_core::workbench_records::{
                        DispositionAction, ProjectDispositionOutcome, RecordClass, RecordReference,
                        RetentionMode,
                    };
                    assert!(matches!(
                        *live.lock().unwrap(),
                        Change::Publication | Change::Unobserved
                    ));
                    assert_eq!(project.to_string(), PROJECT);
                    assert_eq!(request.index_id.to_string(), INDEX);
                    assert_eq!(window.id, Incarnation::from_bytes([2; 16]));
                    assert_eq!(request.selection.index_ids, [request.index_id]);
                    assert_eq!(request.selection.project_ids, [project]);
                    let DispositionAction::Save { evidence, .. } = request.request else {
                        panic!("expected Save on the scoped record owner");
                    };
                    let [item] = evidence.as_slice() else {
                        panic!("expected one citation")
                    };
                    assert_eq!(item.locator.publication.generation, 1);
                    assert_eq!(
                        item.locator.content_sha256,
                        Some(Sha256Digest::from_bytes([0xcc; 32]))
                    );
                    assert_eq!(item.locator.source_relative_path, "api/relationship.ts");
                    assert_eq!(item.excerpt.as_deref(), Some("ledger.lookup('settlement')"));
                    let result = serde_json::to_value(ProjectDispositionOutcome::Saved {
                        id: request.id,
                        saved_at_ms: 1,
                        retention: RetentionMode::UntilRemoved.stamp(1).unwrap(),
                        capture: None,
                        evidence: vec![RecordReference {
                            id: item.id,
                            class: RecordClass::SelectedEvidence,
                            locator: Some(item.locator.clone()),
                        }],
                        evidence_omitted: false,
                    })?;
                    write_message(
                        &mut stream,
                        &ControlResponse::WorkbenchRecords { result },
                        wait,
                    )
                    .await?;
                    continue;
                }
                ControlMethod::ToolsCall {
                    tool,
                    selection,
                    arguments,
                    ..
                } => {
                    assert!(matches!(selection, ToolSelection::Window { window_id, .. }
                        if window_id == Incarnation::from_bytes([2;16])));
                    if tool == "airk_query_scope" {
                        let state = *live.lock().unwrap();
                        let result = if matches!(
                            command,
                            "/revoked"
                                | "/outer-revoked"
                                | "/outer-status-denied-revoked"
                                | "/catalog-preview"
                                | "/catalog-preview-timeout"
                                | "/ordinary-revoked"
                        ) && matches!(state, Change::Scope)
                        {
                            json!({"isError":true,"structuredContent":{"error":{"code":"scoped_read_unavailable"}}})
                        } else {
                            json!({"isError":false,"structuredContent":scope_listing(state, &arguments)})
                        };
                        write_message(&mut stream, &ControlResponse::ToolResult { result }, wait)
                            .await?;
                        continue;
                    }
                    if tool == "airk_read_file" && command.starts_with("/cut-range") {
                        assert_eq!(arguments["index_ids"], json!([INDEX]));
                        assert_eq!(arguments["project_ids"], json!([PROJECT]));
                        assert_eq!(arguments["path"], "api/relationship.ts");
                        assert_eq!(arguments["start_line"], 52);
                        let short = command.ends_with("-short-expired");
                        assert_eq!(arguments["end_line"], if short { 53 } else { 54 });
                        assert_eq!(
                            arguments["origin_publication"],
                            observation(Change::None)["ranking"][0]["origin"]["publication"]["token"]
                        );
                        assert_eq!(arguments["max_bytes"], 4096);
                        let result = if command.ends_with("-expired") {
                            json!({"isError":true,"structuredContent":{"error":{"code":"origin_publication_expired"}}})
                        } else {
                            let mut body = observation(Change::None);
                            let hit = &mut body["members"][0]["result"]["hits"][0];
                            hit["citation"]["start_line"] = json!(52);
                            hit["citation"]["end_line"] = json!(54);
                            hit["citation"]["location"] = json!({"Lines":{"start":52,"end":54}});
                            hit["text"] = json!(
                                "    fn settlement() {\n    complete middle\n    complete last\n"
                            );
                            if command == "/cut-range-over-budget" {
                                hit["text"] = json!(format!(
                                    "    fn settlement() {{\n    complete middle\n{}\n",
                                    "x".repeat(4096)
                                ));
                            }
                            if command == "/cut-range-packet-budget" {
                                // The line text fits the read limit but takes more space
                                // with the native attachment envelope and provenance.
                                hit["text"] = json!(format!(
                                    "    fn settlement() {{\n    complete middle\n{}\n",
                                    "x".repeat(3980)
                                ));
                            }
                            if command == "/cut-range-foreign-root" {
                                body["ranking"][0]["origin"]["source_root_id"] =
                                    json!("src_44444444444444444444444444444444");
                            }
                            json!({"isError":false,"structuredContent":body})
                        };
                        write_message(&mut stream, &ControlResponse::ToolResult { result }, wait)
                            .await?;
                        continue;
                    }
                    if tool == "airk_read_file" && arguments.contains_key("origin_publication") {
                        // Attaching reads the passage again as source lines.
                        let body = observation(*live.lock().unwrap());
                        let result = json!({"isError":false,"structuredContent":body});
                        write_message(&mut stream, &ControlResponse::ToolResult { result }, wait)
                            .await?;
                        continue;
                    }
                    if command.starts_with("/ordinary-")
                        && !matches!(tool.as_str(), "airk_search" | "airk_status")
                    {
                        *refusal_calls.lock().unwrap() += 1;
                        let code = if command == "/ordinary-unavailable" {
                            "scoped_read_unavailable"
                        } else {
                            "scope_refused"
                        };
                        let result = json!({"isError":true,"structuredContent":{"error":{
                            "code":code, "message":"This read is outside the current scope."
                        }}});
                        write_message(&mut stream, &ControlResponse::ToolResult { result }, wait)
                            .await?;
                        continue;
                    }
                    assert_eq!(arguments["project_ids"], json!([PROJECT]));
                    assert_eq!(arguments["index_ids"], json!([INDEX]));
                    assert_eq!(arguments["member_availability"], "report");
                    if tool == "airk_search" {
                        if command == "/scoring-off-search" && arguments["query"] == "refused" {
                            let result = json!({"isError": true, "structuredContent": {"error": {
                                "code": "read_failed",
                                "message": "The fixture refused this search."
                            }}});
                            write_message(
                                &mut stream,
                                &ControlResponse::ToolResult { result },
                                wait,
                            )
                            .await?;
                            continue;
                        }
                        assert_eq!(arguments["query"], "settlement");
                        if command == "/scoring-off-search" && status_calls == 1 {
                            assert_eq!(arguments["cursor"], "fixture-continuation");
                        }
                    } else {
                        assert_eq!(tool, "airk_status");
                    }
                    if (command.starts_with("/outer-") || command == "/catalog-preview")
                        && tool == "airk_status"
                        && !matches!(*live.lock().unwrap(), Change::None)
                    {
                        let result = if command.starts_with("/outer-status-denied")
                            || command == "/catalog-preview"
                        {
                            json!({"isError":true,"structuredContent":{"error":{"code":"scoped_read_unavailable"}}})
                        } else {
                            // Native refusal retained from board 09 at 80 columns.
                            json!({"isError":true,"structuredContent":{"error":{
                                "code":"combined_status_timeout","fresh_brokerage_required":true,"query_replay_safe":false,
                                "query_submitted":null,"retryable":true,"stage":if command=="/outer-prepare" {"prepare"} else {"observation"}
                            },"member_observations":{"state":"unknown","members":null,"selection_confirmed":false}}})
                        };
                        write_message(&mut stream, &ControlResponse::ToolResult { result }, wait)
                            .await?;
                        continue;
                    }
                    if tool == "airk_status"
                        && ((command == "/timeout"
                            && matches!(*live.lock().unwrap(), Change::Unobserved))
                            || (command == "/catalog-preview-timeout"
                                && matches!(*live.lock().unwrap(), Change::Scope)))
                    {
                        let result = json!({"isError":true,"structuredContent":{"error":{
                            "code":"member_deadline_exhausted","retryable":true}}});
                        write_message(&mut stream, &ControlResponse::ToolResult { result }, wait)
                            .await?;
                        continue;
                    }
                    let mut body = observation(*live.lock().unwrap());
                    if command.starts_with("/cut-range") && tool == "airk_search" {
                        let hit = &mut body["members"][0]["result"]["hits"][0];
                        hit["citation"]["start_line"] = json!(52);
                        hit["citation"]["end_line"] = json!(54);
                        hit["citation"]["location"] = json!({"Lines":{"start":52,"end":54}});
                        hit["text"] = json!("fn settlement() {\n    complete middle\n    part");
                        hit["truncated"] = json!(!command.contains("-unmarked"));
                        if command.ends_with("-short-expired") {
                            hit["citation"]["end_line"] = json!(53);
                            hit["citation"]["location"] = json!({"Lines":{"start":52,"end":53}});
                            hit["text"] = json!("settlement() {\n    part");
                        }
                    }
                    if matches!(command, "/alias" | "/wrong-alias") && tool == "airk_search" {
                        let alias = if command == "/alias" {
                            "shared"
                        } else {
                            "other"
                        };
                        body["members"][0]["result"]["hits"][0]["citation"]["path"] =
                            json!(format!("@{alias}/api/relationship.ts"));
                        body["members"][0]["result"]["source_verification"] = json!({
                            "references":[{"result_pointer":"/hits/0/citation","source_id":"source-1"}],
                            "sources":[{"id":"source-1","path":"@shared/api/relationship.ts",
                                "source_relative_path":"api/relationship.ts","source_root_id":"src_33333333333333333333333333333333"}]});
                    }
                    if command == "/wrong-binding" && tool == "airk_search" {
                        body["publication_vector"]["authority"] = json!("ce".repeat(32));
                    }
                    if command == "/foreign" && tool == "airk_search" {
                        body["ranking"][0]["origin"]["source_root_id"] =
                            json!("src_44444444444444444444444444444444");
                    }
                    json!({"isError":false,"structuredContent":body})
                }
                ControlMethod::HttpEndpoint if command.starts_with("/catalog-preview") => {
                    write_message(
                        &mut stream,
                        &ControlResponse::Failure {
                            code: "endpoint_unavailable".into(),
                        },
                        wait,
                    )
                    .await?;
                    continue;
                }
                ControlMethod::WorkbenchScoring {
                    request: ScoringRequest::Status,
                } if command == "/scoring-off-search" => {
                    status_calls += 1;
                    assert_eq!(
                        published.load(Ordering::SeqCst),
                        status_calls,
                        "Search must publish its native result before the status request"
                    );
                    match status_calls {
                        1 => {}
                        2 => {
                            held_status = Some(stream);
                            continue;
                        }
                        3 => {
                            assert!(held_status.take().is_some());
                            write_message(
                                &mut stream,
                                &ControlResponse::Failure {
                                    code: "registry_busy".into(),
                                },
                                wait,
                            )
                            .await?;
                            continue;
                        }
                        _ => panic!("A refused search must not query scoring status"),
                    }
                    let scoring = ScoringStatus {
                        schema: airk_core::workbench_scoring::STATUS_SCHEMA.into(),
                        configuration_revision: "fixture-settings".into(),
                        search_enabled: false,
                        screen_context_enabled: true,
                        target: None,
                        model: "Fixture scorer".into(),
                        model_revision: "fixture".into(),
                        catalog_sha256: Sha256Digest::from_bytes([0xcd; 32]),
                        verification: airk_core::workbench_scoring::Verification::Verified,
                        availability: None,
                        ordinary_retrieval: true,
                    };
                    write_message(
                        &mut stream,
                        &ControlResponse::WorkbenchScoring { scoring },
                        wait,
                    )
                    .await?;
                    continue;
                }
                ControlMethod::WorkbenchScoring { .. } | ControlMethod::WindowClose { .. } => {
                    Value::Null
                }
                other => panic!(
                    "unexpected control method: {}",
                    serde_json::to_value(other)?
                ),
            };
            write_message(&mut stream, &ControlResponse::ToolResult { result }, wait).await?;
        }
        Ok::<_, anyhow::Error>(())
    };
    let client = tokio::task::spawn_blocking(move || {
        let _done = done;
        let cursor = WorkbenchTurnCursor {
            owner_id: Incarnation::from_bytes([1; 16]),
            conversation_id: Incarnation::from_bytes([2; 16]),
            click_id: Incarnation::from_bytes([3; 16]),
            sequence: 1,
        };
        let mut chat =
            console_with_active_turn(temp.path(), &cursor, Incarnation::from_bytes([4; 16]));
        chat.scope.fixture_grant(
            WindowScopeSelection {
                namespace: Incarnation::from_bytes([9; 16]),
                expected_catalog_revision: CatalogRevision::INITIAL,
                index_ids: vec![INDEX.parse().unwrap()],
                project_ids: vec![PROJECT.parse().unwrap()],
            },
            chat.draft.read_scope_id,
        );
        chat.draft.context_enabled = true;
        chat.draft.attachment_budget_bytes = Some(4096);
        let mut stdout = PublishedSearchOutput {
            bytes: Vec::new(),
            lines: result_lines,
        };
        let mut stderr = Vec::new();
        let mut input = io::empty();
        let mut streams = Io {
            read_attempt: None,
            stdin: &mut input,
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output: Output::Json,
            io: &mut streams,
        };
        let initial = chat.line(&mut cx, "/search settlement".into(), |_| unreachable!());
        if command == "/wrong-binding" {
            assert_eq!(initial.unwrap_err().code, "workbench_scope_changed");
            assert!(chat.search.passages.is_empty());
            return;
        }
        if command == "/wrong-alias" {
            assert_eq!(initial.unwrap_err().code, "workbench_search_unavailable");
            assert!(chat.search.passages.is_empty());
            return;
        }
        if command == "/foreign" {
            assert_eq!(initial.unwrap_err().code, "workbench_search_out_of_scope");
            assert!(chat.search.passages.is_empty() && chat.draft.evidence.is_empty());
            return;
        }
        initial.unwrap();
        assert_eq!(chat.search.passages.len(), 1);
        assert!(chat.search.binding.is_some() && chat.search.cursor.is_some());
        assert_eq!(chat.search.query, "settlement");
        if command == "/scoring-off-search" {
            let notice = "Showing index order because local scoring is off.";
            assert_eq!(
                chat.disclosures("Search", 0, None).matches(notice).count(),
                1
            );
            for line in ["/more", "/search settlement"] {
                chat.line(&mut cx, line.into(), |_| unreachable!()).unwrap();
                assert_eq!(
                    chat.disclosures("Search", 0, None).matches(notice).count(),
                    1,
                    "{line}"
                );
            }
            let refusal = chat
                .line(&mut cx, "/search refused".into(), |_| unreachable!())
                .unwrap_err();
            assert_eq!(refusal.code, "read_failed");
            assert_eq!(refusal.message, "The fixture refused this search.");
            assert!(chat.search.binding.is_none());
            let output: Vec<Value> = String::from_utf8_lossy(&stdout.bytes)
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(output.len(), 4);
            assert_eq!(
                output[3]["structuredContent"]["error"]["message"],
                refusal.message
            );
            assert!(!String::from_utf8_lossy(&stdout.bytes).contains(notice));
            assert_eq!(String::from_utf8_lossy(&stderr).matches(notice).count(), 3);
            return;
        }
        if command == "/review confirm" {
            chat.line(&mut cx, "/evidence add 1".into(), |_| unreachable!())
                .unwrap();
            for fields in [
                "new hold",
                "subject Hold release sign-off for the payout exporter",
                "first The draft report marks both settlement dates as verified.",
                "second The indexed worker verifies only the posting date.",
                "basis Review the settlement date check before signing off.",
                "author Maya Chen",
                "save",
            ] {
                chat.decision(&mut cx, fields).unwrap();
            }
            let (armed, decision) = chat.decision.save_action().unwrap();
            assert!(armed);
            observe_review(&chat);
            *head.lock().unwrap() = change;
            let result = chat.decision(&mut cx, &format!("confirm {decision}"));
            if matches!(change, Change::Scope) {
                assert_eq!(result.unwrap_err().code, "workbench_scope_changed");
            } else {
                result.unwrap();
                assert_eq!(chat.decision.status, "Saved · 1 citation");
                assert_eq!(
                    chat.decision.panels(None).side.unwrap().1.trim(),
                    "api/relationship.ts:1"
                );
                observe_review(&chat);
            }
            return;
        }
        if command == "/send" {
            confirmed_send(&mut chat, &mut cx, &head, change);
            return;
        }
        *head.lock().unwrap() = change;
        if command.starts_with("/cut-range") {
            chat.line(&mut cx, "/evidence add 1".into(), |_| unreachable!())
                .unwrap();
            let item = &chat.draft.evidence[0];
            let lines = item.lines.unwrap();
            if command.ends_with("-short-expired") {
                // No line of it is known to be whole, and the source is gone.
                assert_eq!(item.reviewed_excerpt().unwrap(), "settlement() {\n    part");
                assert!(
                    Panels::evidence(&chat).choices[0]
                        .detail
                        .contains("First and last lines can be cut")
                );
            } else if matches!(command, "/cut-range" | "/cut-range-unmarked") {
                assert_eq!(
                    item.reviewed_excerpt().unwrap(),
                    "    fn settlement() {\n    complete middle\n    complete last\n"
                );
                assert_eq!((lines.first, lines.last), (52, 54));
            } else {
                assert_eq!(item.reviewed_excerpt().unwrap(), "    complete middle\n");
                assert_eq!((lines.first, lines.last), (53, 53));
                let panel = Panels::evidence(&chat);
                assert!(
                    panel.choices[0]
                        .detail
                        .contains("First and last excerpt lines omitted")
                );
            }
            let prepared = freeze_turn(&chat.draft, chat.draft.revision, item.id);
            let TurnOutcome::Ready { receipt, .. } = prepared.outcome else {
                panic!("the cut attachment must prepare");
            };
            assert_eq!(receipt.included_item_ids, [item.id]);
            assert!(receipt.attachment_bytes <= 4096);
            return;
        }
        if command.starts_with("/ordinary-") {
            chat.active = None;
            let described = json!({
                "namespace": Incarnation::from_bytes([9;16]),
                "catalog_revision": 1, "project_id": PROJECT,
                "state": "catalogued", "members": [], "members_truncated": false
            });
            let mut next = described.clone();
            if command == "/ordinary-foreign" {
                next["namespace"] = json!(Incarnation::from_bytes([10; 16]));
            }
            if command == "/ordinary-older" {
                chat.scope.fixture_grant(
                    WindowScopeSelection {
                        namespace: Incarnation::from_bytes([9; 16]),
                        expected_catalog_revision: CatalogRevision::INITIAL.next().unwrap(),
                        index_ids: vec![INDEX.parse().unwrap()],
                        project_ids: vec![PROJECT.parse().unwrap()],
                    },
                    chat.draft.read_scope_id,
                );
            }
            chat.scope.fixture_catalog(described, next);
            let line = match command {
                "/ordinary-document"
                | "/ordinary-unavailable"
                | "/ordinary-revoked"
                | "/ordinary-foreign"
                | "/ordinary-older" => "/read-document outside.md",
                "/ordinary-find" => "/find relay",
                "/ordinary-impact" => "/impact src/main.rs",
                "/ordinary-related" => "/related relay",
                "/ordinary-map" => "/map all",
                "/ordinary-tests" => "/tests src/main.rs",
                "/ordinary-records" => "/records",
                "/ordinary-record" => "/record decision 0",
                _ => unreachable!(),
            };
            let error = chat
                .run_scoped(&mut cx, catalog_read_command(line), false, |chat, cx| {
                    chat.line(cx, line.into(), |_| unreachable!())
                })
                .unwrap_err();
            if matches!(
                command,
                "/ordinary-revoked" | "/ordinary-foreign" | "/ordinary-older"
            ) {
                assert!(
                    error.message.contains("could not be refreshed"),
                    "{error:?}"
                );
            } else {
                assert_eq!(
                    error.code,
                    if command == "/ordinary-unavailable" {
                        "scoped_read_unavailable"
                    } else {
                        "scope_refused"
                    }
                );
                assert_eq!(error.message, "This read is outside the current scope.");
            }
            assert_eq!(*ordinary_calls.lock().unwrap(), 1);
            assert_eq!(chat.search.query, "settlement");
            return;
        }
        if command.starts_with("/catalog-preview") {
            chat.active = None;
            chat.adapter = "copilot".into();
            chat.draft.prompt = "Keep this draft.".into();
            let error = chat
                .run_scoped(&mut cx, true, false, |chat, cx| chat.prepare(cx))
                .unwrap_err();
            assert!(
                error.message.contains("folders could not be confirmed"),
                "{error:?}"
            );
            assert!(error.message.contains("/preview"), "{error:?}");
            assert_eq!(chat.draft.prompt, "Keep this draft.");
            assert_eq!(chat.search.query, "settlement");
            return;
        }
        if command == "/revoked" {
            let revoked = chat
                .line(&mut cx, "/evidence add 1".into(), |_| unreachable!())
                .unwrap_err();
            assert_eq!(revoked.code, "scoped_read_unavailable");
            assert!(chat.search.passages.is_empty() && chat.draft.evidence.is_empty());
            return;
        }
        if command == "/excerpt-after-publication" {
            let origin = &chat.search.passages[0].origin;
            assert_eq!(origin.publication.generation, 1);
            let current = chat.scope.search_binding().unwrap();
            assert_eq!(current.published(), (1, 1));
            let changed = chat
                .search
                .binding
                .as_ref()
                .unwrap()
                .verify(&current)
                .unwrap_err();
            assert!(
                changed
                    .message
                    .contains("indexed version 1 to indexed version 2")
            );
            chat.line(&mut cx, "/excerpt 1".into(), |_| unreachable!())
                .unwrap();
            let displayed = String::from_utf8(stderr).unwrap();
            assert!(displayed.contains("ledger.lookup('settlement')"));
            assert!(displayed.contains("may be out of date"), "{displayed}");
            return;
        }
        if command == "/retain" {
            let observation = search::SearchBinding::read(&observation(change)).unwrap();
            chat.observe_read_status(Some(&observation));
            if matches!(change, Change::Unobserved) {
                assert!(
                    chat.search
                        .coverage_with(&chat.unverified)
                        .contains("Contracts · could not verify")
                );
            }
            // A whole status deadline marks the member, and the catalog owner still verifies the grant.
            chat.observe_read_status(None);
            assert!(
                chat.search
                    .coverage_with(&chat.unverified)
                    .contains("Contracts · could not verify")
            );
        }
        if command.starts_with("/outer-") {
            let current = chat.scope.search_binding();
            if !matches!(command, "/outer-timeout" | "/outer-status-denied") {
                let Err(error) = current else {
                    panic!("Expected refusal after outer timeout")
                };
                let code = match command {
                    "/outer-revoked" | "/outer-status-denied-revoked" => "scoped_read_unavailable",
                    "/outer-narrowed" => "workbench_scope_changed",
                    "/outer-prepare" => "combined_status_timeout",
                    _ => unreachable!(),
                };
                assert_eq!(error.code, code);
                assert!(chat.draft.evidence.is_empty());
                return;
            }
            let current = current.unwrap();
            chat.search
                .binding
                .as_ref()
                .unwrap()
                .verify_scope(&current)
                .unwrap();
            assert_eq!(current.published(), (0, 1));
            chat.observe_read_status(Some(&current));
            assert!(
                chat.search
                    .coverage_with(&chat.unverified)
                    .contains("Contracts · could not verify")
            );
        }
        if command == "/timeout" {
            chat.active = None;
            let Err(deadline) = chat.scope.search_binding() else {
                panic!("expected a status deadline")
            };
            assert_eq!(
                deadline.code,
                airk_core::workbench_admission::PUBLICATION_UNVERIFIED
            );
            chat.scope.live_read_grant().unwrap();
            chat.observe_read_status(None);
        }
        if matches!(change, Change::None)
            || matches!(
                command,
                "/retain" | "/timeout" | "/outer-timeout" | "/outer-status-denied"
            )
        {
            chat.line(&mut cx, "/excerpt 1".into(), |_| unreachable!())
                .unwrap();
            chat.line(&mut cx, "/evidence add 1".into(), |_| unreachable!())
                .unwrap();
            if command == "/timeout" {
                assert!(chat.review.is_none() && chat.confirmation.is_none());
                assert!(
                    chat.search
                        .coverage_with(&chat.unverified)
                        .contains("could not verify")
                );
            }
            let item = &chat.draft.evidence[0];
            assert_eq!(
                serde_json::to_value(&item.origin).unwrap(),
                observation(Change::None)["ranking"][0]["origin"]
            );
            assert_eq!(item.original_text, "ledger.lookup('settlement')");
            assert_eq!(item.lines.as_ref().unwrap().first, 1);
            let TurnOutcome::Ready { request, receipt } = freeze_turn(
                &chat.draft,
                chat.draft.revision,
                Incarnation::from_bytes([8; 16]),
            )
            .outcome
            else {
                panic!("ready frozen attachment expected")
            };
            assert_eq!(receipt.attachment_budget_bytes, 4096);
            assert!(request.attachment_bytes().len() <= 4096);
            assert_eq!(receipt.included_item_ids, vec![item.id]);
            assert!(
                String::from_utf8(stdout.bytes)
                    .unwrap()
                    .contains("ledger.lookup")
            );
        } else {
            let error = chat
                .line(&mut cx, command.into(), |_| unreachable!())
                .unwrap_err();
            assert_eq!(
                error.code,
                match change {
                    Change::Scope => "workbench_scope_changed",
                    Change::Publication => "workbench_search_revision_changed",
                    Change::None | Change::Unobserved | Change::Unpublished => unreachable!(),
                }
            );
            assert!(chat.search.binding.is_none() && chat.search.cursor.is_none());
            assert_eq!(chat.search.query, "settlement");
            assert!(chat.search.passages.is_empty());
            assert_eq!(
                chat.check_search_scope().unwrap_err().code,
                "workbench_search_unavailable"
            );
            assert!(chat.draft.evidence.is_empty());
        }
    });
    let (client, served) = tokio::join!(client, serve);
    client?;
    served
}

#[test]
fn ranked_origins_must_belong_to_the_selected_project_and_member_publication() {
    let mut outside = observation(Change::None);
    outside["ranking"][0]["origin"]["project_ids"] =
        json!(["prj_99999999999999999999999999999999"]);
    assert!(search::SearchPage::read("settlement", &outside).is_none());
    let mut stale = observation(Change::None);
    stale["publication_vector"] = observation(Change::Publication)["publication_vector"].take();
    assert!(search::SearchPage::read("settlement", &stale).is_none());
    let mut substituted = observation(Change::None);
    substituted["members"][0]["result"]["hits"][0]["citation"]["path"] = json!("api/other.ts");
    assert!(search::SearchPage::read("settlement", &substituted).is_none());
}

#[test]
fn an_unobserved_status_overrides_an_earlier_observed_absence_in_coverage() {
    let mut absent = observation(Change::Unpublished);
    absent["ranking"] = json!([]);
    absent["members"][0]["is_error"] = json!(true);
    absent["members"][0]["result"] = json!({"error":{"code":"read_failed"}});
    let page = search::SearchPage::read("settlement", &absent).unwrap();
    assert!(page.coverage.contains("Contracts · unpublished"));
    let current = search::SearchBinding::read(&observation(Change::Unobserved)).unwrap();
    let shown = page.coverage_with(&current.unverified_members());
    assert!(shown.contains("Contracts · could not verify"));
    assert!(!shown.contains("unpublished"));
}

#[test]
fn a_retained_fixture_survives_a_publication_change_only_inside_the_original_scope() {
    let selected = observation(Change::None);
    let mut source: airk_core::combined_reads::QualifiedOrigin =
        serde_json::from_value(selected["ranking"][0]["origin"].clone()).unwrap();
    for state in [Change::Publication, Change::Unobserved, Change::Unpublished] {
        let binding = search::SearchBinding::read(&observation(state)).unwrap();
        assert!(binding.in_scope(&source));
        assert!(!binding.includes(&source));
    }
    source.project_ids = vec!["prj_99999999999999999999999999999999".parse().unwrap()];
    assert!(
        !search::SearchBinding::read(&selected)
            .unwrap()
            .in_scope(&source)
    );
}

#[tokio::test]
async fn single_index_search_reopens_and_attaches_the_returned_passage() -> anyhow::Result<()> {
    exercise(Change::None, "").await
}

#[tokio::test]
async fn console_search_explains_disabled_local_scoring_once() -> anyhow::Result<()> {
    exercise(Change::None, "/scoring-off-search").await
}

#[tokio::test]
async fn changed_scope_disposes_of_every_cached_search_action() -> anyhow::Result<()> {
    for command in ["/excerpt 1", "/evidence add 1", "/more"] {
        exercise(Change::Scope, command).await?;
    }
    Ok(())
}

#[tokio::test]
async fn excerpt_shows_the_old_publication_with_a_warning_after_republish() -> anyhow::Result<()> {
    exercise(Change::Publication, "/excerpt-after-publication").await
}

#[tokio::test]
async fn retained_passages_keep_their_provenance_but_continuations_cannot_substitute_a_publication()
-> anyhow::Result<()> {
    exercise(Change::Publication, "/retain").await?;
    exercise(Change::Unobserved, "/retain").await?;
    exercise(Change::Unobserved, "/timeout").await?;
    exercise(Change::Publication, "/more").await
}

#[tokio::test]
async fn observation_timeout_readmits_only_the_original_live_catalog_grant() -> anyhow::Result<()> {
    exercise(Change::Unobserved, "/outer-timeout").await?;
    exercise(Change::Scope, "/outer-revoked").await?;
    exercise(Change::Scope, "/outer-narrowed").await?;
    exercise(Change::Unobserved, "/outer-prepare").await
}

#[tokio::test]
async fn ordinary_terminal_refusals_keep_the_native_reason_without_replaying() -> anyhow::Result<()>
{
    for command in [
        "/ordinary-document",
        "/ordinary-unavailable",
        "/ordinary-find",
        "/ordinary-impact",
        "/ordinary-related",
        "/ordinary-map",
        "/ordinary-tests",
        "/ordinary-records",
        "/ordinary-record",
        "/ordinary-foreign",
        "/ordinary-older",
    ] {
        exercise(Change::None, command).await?;
    }
    exercise(Change::Scope, "/ordinary-revoked").await
}

#[tokio::test]
async fn catalog_preview_refusal_keeps_the_draft_and_explains_how_to_check_again()
-> anyhow::Result<()> {
    exercise(Change::Scope, "/catalog-preview").await?;
    exercise(Change::Scope, "/catalog-preview-timeout").await
}

#[tokio::test]
async fn partial_status_refusal_readmits_only_a_live_console_grant() -> anyhow::Result<()> {
    exercise(Change::Unobserved, "/outer-status-denied").await?;
    exercise(Change::Scope, "/outer-status-denied-revoked").await
}

#[tokio::test]
async fn revoked_grants_and_foreign_roots_refuse_cached_evidence() -> anyhow::Result<()> {
    exercise(Change::Scope, "/revoked").await?;
    exercise(Change::None, "/foreign").await?;
    exercise(Change::None, "/wrong-alias").await?;
    exercise(Change::None, "/wrong-binding").await?;
    exercise(Change::None, "/alias").await
}

fn confirmed_send(chat: &mut Chat, cx: &mut Context, head: &Mutex<Change>, change: Change) {
    // Only the private vendor owner is replaced. Search, the final status read,
    // packet preparation and the physical console's confirmation use their normal paths.
    let exchanges = Arc::new(Mutex::new(Vec::new()));
    let seen = exchanges.clone();
    let mut prepared_bytes = None;
    chat.owner.fixture_exchange = Some(Box::new(move |request| match request {
        Request::PrepareTurn(input) => {
            seen.lock().unwrap().push("preview");
            let frozen = freeze_turn(
                &input.draft,
                input.viewed_revision,
                Incarnation::from_bytes([8; 16]),
            );
            let TurnOutcome::Ready { request, .. } = &frozen.outcome else {
                panic!("expected a ready native preview");
            };
            prepared_bytes = Some(serde_json::to_string(request).unwrap());
            Outcome::TurnPrepared {
                result: Box::new(frozen),
                binding: Box::new(WorkbenchAdmissionBinding {
                    adapter_id: input.adapter_id,
                    adapter_version: "fixture".into(),
                    executable: "fixture".into(),
                    destination: input.draft.destination,
                    working_directory: input.working_directory.clone(),
                    intended_write_folder: Some(input.working_directory),
                    history: input.history,
                    turn_kind: input.turn_kind,
                    effective_edit_mode: input.edit_mode,
                    permission_revision: input.permission_revision,
                }),
                preview_binding: input.preview_binding,
                evidence_warnings: vec![
                    WorkbenchEvidenceWarning {
                        item_id: input.draft.evidence[0].id,
                        status: match change {
                            Change::Unobserved => SnapshotStatus::CouldNotVerify,
                            Change::Publication => SnapshotStatus::Changed,
                            _ => SnapshotStatus::Current,
                        },
                    },
                    WorkbenchEvidenceWarning {
                        item_id: Incarnation::from_bytes([22; 16]),
                        status: SnapshotStatus::Changed,
                    },
                ],
                screen_context_scoring: None,
                billing: WorkbenchBilling::Unknown,
            }
        }
        Request::WorkbenchAdmissionClaim(claim) => {
            use airk_core::{
                workbench_admission::WorkbenchSnapshotWarning, workbench_records::SnapshotStatus,
            };
            let WorkbenchAdmissionControl::Prepared {
                send_anyway,
                current_scope,
                ..
            } = *claim
            else {
                panic!("expected prepared admission");
            };
            seen.lock().unwrap().push("admission");
            match change {
                Change::None => Outcome::WorkbenchAdmissionHeld {},
                _ if send_anyway => Outcome::WorkbenchAdmissionHeld {},
                _ => Outcome::SnapshotWarning {
                    sources: vec![WorkbenchSnapshotWarning {
                        index_id: current_scope.index_ids[0],
                        status: if matches!(change, Change::Unobserved) {
                            SnapshotStatus::CouldNotVerify
                        } else {
                            SnapshotStatus::Changed
                        },
                    }],
                },
            }
        }
        Request::Send(turn) => {
            assert_eq!(prepared_bytes.as_deref(), Some(turn.packet.get()));
            let packet: TurnRequest = serde_json::from_str(turn.packet.get()).unwrap();
            assert!(
                std::str::from_utf8(packet.attachment_bytes())
                    .unwrap()
                    .contains("ledger.lookup")
            );
            seen.lock().unwrap().push("send");
            Outcome::Refused {
                code: if matches!(change, Change::Publication) {
                    airk_core::workbench_admission::SEND_CLAIM_EXPIRED.into()
                } else {
                    "fixture_end_of_delivery".into()
                },
                retryable: false,
            }
        }
        Request::CloseOwner {} => Outcome::OwnerClosed {},
        _ => panic!("unexpected owner request during Send"),
    }));
    chat.active = None;
    chat.line(cx, "/evidence add 1".into(), |_| unreachable!())
        .unwrap();
    let held = chat.review.as_ref().expect("ready preview");
    assert_eq!(
        held.receipt.included_item_ids,
        vec![chat.draft.evidence[0].id]
    );
    let preview = Panels::preview(chat);
    let labels: Vec<_> = preview
        .side_lines
        .iter()
        .filter_map(|line| line.badge.map(|badge| (badge, line.text.as_str())))
        .collect();
    let expected = match change {
        Change::Unobserved => vec![(
            "May be out of date · Could not verify",
            "api/relationship.ts · Lines 1–1",
        )],
        Change::Publication => vec![("May be out of date", "api/relationship.ts · Lines 1–1")],
        _ => vec![],
    };
    assert_eq!(labels, expected);
    chat.line(cx, "/send".into(), |_| unreachable!()).unwrap();
    let confirmation = format!(
        "SEND {}",
        challenge_text(chat.confirmation.as_ref().unwrap())
    );
    // The keyboard check still sees the reviewed publication.
    chat.search
        .binding
        .as_ref()
        .unwrap()
        .verify(&chat.scope.search_binding().unwrap())
        .unwrap();
    *head.lock().unwrap() = change;
    let first = chat.line(cx, confirmation, |_| unreachable!());
    if matches!(change, Change::None) {
        assert!(
            first.is_err(),
            "the mock vendor ends delivery with a fixture refusal"
        );
        assert_eq!(*exchanges.lock().unwrap(), ["preview", "admission", "send"]);
    } else {
        first.unwrap();
        assert!(chat.review.as_ref().unwrap().send_anyway);
        assert_eq!(*exchanges.lock().unwrap(), ["preview", "admission"]);
        chat.line(cx, "/send".into(), |_| unreachable!()).unwrap();
        let confirmation = format!(
            "SEND {}",
            challenge_text(chat.confirmation.as_ref().unwrap())
        );
        let refusal = chat.line(cx, confirmation, |_| unreachable!()).unwrap_err();
        if matches!(change, Change::Publication) {
            assert_eq!(refusal.code, "workbench_send_claim_expired");
            assert_eq!(
                refusal.message,
                "This Send expired before it started. Preview again."
            );
            let again = chat
                .line(cx, "/send".into(), |_| unreachable!())
                .unwrap_err();
            assert_eq!(again.code, "workbench_preview_required");
        }
        assert_eq!(
            *exchanges.lock().unwrap(),
            ["preview", "admission", "admission", "send"]
        );
    }
    assert!(chat.review.is_none() && chat.confirmation.is_none() && chat.active.is_none());
}

#[tokio::test]
async fn staged_decision_saves_retained_evidence_and_refuses_a_scope_change() -> anyhow::Result<()>
{
    exercise(Change::Publication, "/review confirm").await?;
    exercise(Change::Unobserved, "/review confirm").await?;
    exercise(Change::Scope, "/review confirm").await
}

#[tokio::test]
async fn confirmed_send_distinguishes_unobserved_from_observed_absence() -> anyhow::Result<()> {
    exercise(Change::Unobserved, "/send").await?;
    exercise(Change::Unpublished, "/send").await
}

#[tokio::test]
async fn confirmed_send_warns_about_a_member_republished_after_the_keyboard_check()
-> anyhow::Result<()> {
    exercise(Change::Publication, "/send").await
}

#[tokio::test]
async fn confirmed_send_delivers_the_reviewed_attachment_to_the_owner() -> anyhow::Result<()> {
    exercise(Change::None, "/send").await
}

pub(super) async fn release_help_fixture() -> anyhow::Result<String> {
    const QUESTION: &str = "How do I create an index?";
    let release: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../airk-mcp/src/help/content.json"
    )))?;
    let guide = release["topics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|topic| topic["id"] == "index-folder")
        .unwrap()
        .clone();

    let temp = tempfile::tempdir()?;
    let control = temp.path().join("no-service");
    prepare_root(&control)?;
    let mut listener = Listener::bind(&endpoint(&control, "control")?)?;
    let server = async move {
        let mut stream = listener.accept().await?;
        let wait = Duration::from_secs(4);
        let request: ControlRequest = read_message(&mut stream, wait).await?.unwrap();
        let ControlMethod::ToolsCall {
            tool,
            selection,
            arguments,
            ..
        } = request.method
        else {
            panic!("Expected the release Help query");
        };
        assert_eq!(tool, "airk_help");
        assert!(matches!(selection, ToolSelection::Unselected));
        assert_eq!(
            arguments,
            json!({"question": QUESTION}).as_object().unwrap().clone()
        );
        let result = json!({"isError":false,"structuredContent":{
            "version":release["version"], "documents":[guide], "more":[], "truncated":false,
        }});
        write_message(&mut stream, &ControlResponse::ToolResult { result }, wait).await?;
        Ok::<_, anyhow::Error>(())
    };
    let client = tokio::task::spawn_blocking(move || {
        let cursor = WorkbenchTurnCursor {
            owner_id: Incarnation::from_bytes([1; 16]),
            conversation_id: Incarnation::from_bytes([2; 16]),
            click_id: Incarnation::from_bytes([3; 16]),
            sequence: 1,
        };
        let mut chat =
            console_with_active_turn(temp.path(), &cursor, Incarnation::from_bytes([4; 16]));
        chat.active = None;
        chat.retained_result = Some(json!({"previous":"indexed result"}));
        let mut stdin = std::io::empty();
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut io = Io {
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
            read_attempt: None,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output: Output::Text,
            io: &mut io,
        };
        chat.line(&mut cx, format!("/help {QUESTION}"), |_| unreachable!())
            .unwrap();
        assert!(chat.retained_result.is_none());
        assert!(stdout.is_empty());
        String::from_utf8(stderr)
    });
    let (served, shown) = tokio::join!(server, client);
    served?;
    Ok(shown??)
}

#[tokio::test]
async fn console_help_uses_release_guides_and_clears_the_previous_export() -> anyhow::Result<()> {
    let shown = release_help_fixture().await?;
    assert!(shown.contains("1. Create your first index"));
    assert!(shown.contains("Enter /help followed by a guide number."));
    assert!(!shown.contains("index-folder"));
    assert!(!shown.contains("previous"));
    Ok(())
}

const SESSION: &str = "e2c6c8dc2db12590b15e0ce47d9cd756";

pub(super) fn trail_fixture() -> Value {
    let publication =
        observation(Change::None)["ranking"][0]["origin"]["publication"]["token"].clone();
    let projected = |sequence: u8, schema, event: Value, witness, status| {
        json!({
            "row":{"schema":schema,"id":format!("{sequence:02x}").repeat(16),
                "index_id":INDEX,"session_id":SESSION,"turn_id":null,"sequence":sequence,
                "observed_at_ms":1,"saved_at_ms":1,"witness":{"kind":witness,"client":"codex","observation_id":null},
                "status":status,"capture":"full_text","publication":publication,"gaps":[],
                "retention":{"mode":"until_removed","expires_at_ms":null},"event":event},
            "disclosed_capture":"full_text","withheld_text":false
        })
    };
    let statement = projected(
        1,
        "airk.workbench.trail-event/1",
        json!({"kind":"agent_statement","statement_text":"retained answer"}),
        "agent",
        "asserted",
    );
    let read = projected(
        2,
        "airk.workbench.trail-event/3",
        json!({
            "kind":"mcp_read","tool":"find_code","arguments_sha256":"aa".repeat(32),
            "scope_identity":"bb".repeat(32),"catalog_revision":1,
            "publications":{"authority":"bb".repeat(32),"observed_from_unix_ms":1,"observed_to_unix_ms":1,"members":[]},
            "result_sha256":"cc".repeat(32),
            "citations":[{"index_id":INDEX,"source_root_id":"src_33333333333333333333333333333333",
                "source_relative_path":"payout.py","publication":publication,"content_sha256":null,"lines":null}]
        }),
        "workbench_host",
        "observed",
    );
    json!({"schema":"airk.workbench.trail-query/1","result":{"index_id":INDEX,
        "session_id":SESSION,"status":"found","recording":"on","client_coverage":"supported",
        "supported_capture":"full_text","disclosed_capture":"full_text",
        "events":[statement,read,
            projected(3,"airk.workbench.trail-event/1",json!({"kind":"command_exit","execution_id":"44".repeat(16),
                "termination":{"kind":"timeout"}}),"typed_receipt","observed")],
        "unavailable":[{"sequence":5,"turn_id":"55".repeat(16),"reason":"expired"}],
        "gaps":[{"kind":"capture_truncated","count":2}],"summary":{"edited_locations":[],"test_receipt_event_ids":[]},
        "comparisons":[],"related_leads":[],"lead_coverage":"complete","next_cursor":null}})
}

#[cfg(windows)]
pub(super) fn audit_trail_fixture() -> Value {
    let mut result = trail_fixture();
    result["result"]["next_cursor"] = json!("fictional-next-page");
    let events = result["result"]["events"].as_array_mut().unwrap();
    events.truncate(1);
    let row = &mut events[0]["row"];
    row["schema"] = json!("airk.workbench.trail-event/5");
    row["witness"]["kind"] = json!("workbench_host");
    row["status"] = json!("observed");
    row["event"] = json!({"kind":"agent_decision","decision_id":"de".repeat(16),"decision":{
        "stage":"prompt","text":"May I read the settlement schedule?","choices":["allow","deny"],"labels":null
    }});
    result["result"]["unavailable"] = json!([]);
    result["result"]["gaps"] = json!([]);
    result
}

#[test]
fn record_action_guides_invalid_input_to_named_tasks() {
    let temp = tempfile::tempdir().unwrap();
    let cursor = WorkbenchTurnCursor {
        owner_id: Incarnation::from_bytes([1; 16]),
        conversation_id: Incarnation::from_bytes([2; 16]),
        click_id: Incarnation::from_bytes([3; 16]),
        sequence: 1,
    };
    let mut chat = console_with_active_turn(temp.path(), &cursor, Incarnation::from_bytes([4; 16]));
    let mut stdin = std::io::empty();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut io = Io {
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
        read_attempt: None,
        full_responses: false,
        window: None,
    };
    let mut cx = Context {
        output: Output::Json,
        io: &mut io,
    };
    for line in [
        "/record-action",
        "/record-action {",
        r#"/record-action {"action":"recipe","action":"export"}"#,
    ] {
        let error = chat
            .line(&mut cx, line.into(), |_| unreachable!())
            .unwrap_err();
        assert_eq!(
            error.message,
            "Open /records to browse saved work or /transfer to preview an import or export."
        );
    }
    assert!(chat.retained_result.is_none());
}

#[test]
fn exact_record_compatibility_results_name_the_item_and_keep_the_receipt() {
    use airk_core::workbench_records::transfer::owner::Request;
    let request: Request = serde_json::from_value(json!({
        "action": "recipe", "scope": { "index_id": INDEX, "roots": ["src_33333333333333333333333333333333"] },
        "request": { "operation": "save_query", "id": SESSION, "recipe": {
            "title": "Settlement exceptions", "capture": "full_text", "inputs": { "query": "settlement", "mode": "lexical" }
        } }
    })).unwrap();
    let native = json!({"status":"saved","id":SESSION,"saved_at_ms":1792224000000u64,
        "retention":{"mode":"days_90","expires_at_ms":1800000000000u64},"capture":"full_text"});
    let summary = views::record_operation(&request, &native);
    let mut stdin = std::io::empty();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut io = Io {
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
        read_attempt: None,
        full_responses: false,
        window: None,
    };
    let mut cx = Context {
        output: Output::Json,
        io: &mut io,
    };
    let mut retained = None;
    super::super::show_value(&mut cx, &mut retained, &native, &summary).unwrap();
    assert_eq!(retained, Some(native.clone()));
    assert_eq!(serde_json::from_slice::<Value>(&stdout).unwrap(), native);
    let visible = String::from_utf8(stderr).unwrap();
    for text in [
        "Saved search · Settlement exceptions",
        "Retention: 90 days",
        "Expires: 2027-01-15 (UTC)",
        "Open /records",
    ] {
        assert!(visible.contains(text), "{text} missing from {visible}");
    }
    assert!(!visible.contains(SESSION));
}

fn related_screen_reply() -> Value {
    json!({
        "schema": "airk.agent.related/1", "purpose": "change", "revision": "fixture-revision",
        "outcome": "found", "target": { "path": "api/settlements.ts", "range": { "start": 12, "end": 18 } },
        "locations": [{
            "path": "workers/payout.ts", "range": { "start": 28, "end": 32 },
            "role": "caller", "file_role": "source", "basis": "fact", "live": "current",
            "why": "Calls the settlement queue"
        }],
        "tests": [{ "path": "tests/payout.test.ts", "evidence": "reference" }],
        "more": 2, "order": "rule", "dropped": 0
    })
}

pub(super) async fn screen_evidence_fixture() -> anyhow::Result<(Panels, Panels)> {
    let temp = tempfile::tempdir()?;
    let control = temp.path().join("no-service");
    prepare_root(&control)?;
    let mut listener = Listener::bind(&endpoint(&control, "control")?)?;
    let (done, mut finished) = tokio::sync::oneshot::channel::<()>();
    let server = async move {
        let mut reads = 0;
        loop {
            let mut stream = tokio::select! { _ = &mut finished => break, stream = listener.accept() => stream? };
            let wait = Duration::from_secs(4);
            let request: ControlRequest = read_message(&mut stream, wait).await?.unwrap();
            let body = match request.method {
                ControlMethod::ToolsCall {
                    tool,
                    selection,
                    arguments,
                    ..
                } => {
                    assert!(matches!(selection, ToolSelection::Window { window_id, .. }
                        if window_id == Incarnation::from_bytes([2; 16])));
                    match tool.as_str() {
                        "airk_status" => observation(Change::None),
                        "airk_query_scope" => scope_listing(Change::None, &arguments),
                        "related_code" => {
                            reads += 1;
                            assert_eq!(
                                serde_json::to_value(arguments)?,
                                json!({"target":"api/settlements.ts","response_mode":"full"})
                            );
                            related_screen_reply()
                        }
                        _ => panic!("Unexpected tool {tool}"),
                    }
                }
                ControlMethod::WindowClose { .. } => Value::Null,
                other => panic!("Unexpected control method {}", serde_json::to_value(other)?),
            };
            let result = json!({"isError":false,"structuredContent":body});
            write_message(&mut stream, &ControlResponse::ToolResult { result }, wait).await?;
        }
        assert_eq!(
            reads, 1,
            "Viewing and exporting draft evidence must not repeat the tool read"
        );
        Ok::<_, anyhow::Error>(())
    };
    let client = tokio::task::spawn_blocking(move || {
        let _done = done;
        let cursor = WorkbenchTurnCursor {
            owner_id: Incarnation::from_bytes([1; 16]),
            conversation_id: Incarnation::from_bytes([2; 16]),
            click_id: Incarnation::from_bytes([3; 16]),
            sequence: 1,
        };
        let packet_id = Incarnation::from_bytes([4; 16]);
        let mut chat = console_with_active_turn(temp.path(), &cursor, packet_id);
        chat.scope.fixture_grant(
            WindowScopeSelection {
                namespace: Incarnation::from_bytes([9; 16]),
                expected_catalog_revision: CatalogRevision::INITIAL,
                index_ids: vec![INDEX.parse().unwrap()],
                project_ids: vec![PROJECT.parse().unwrap()],
            },
            chat.draft.read_scope_id,
        );
        chat.draft.context_enabled = true;
        chat.draft.attachment_budget_bytes = Some(4096);
        chat.adapter = "codex".into();
        chat.draft.destination = "Coastal Atlas review".into();
        chat.draft.prompt = "Check what reads the settlement queue.".into();
        let mut stdin = io::empty();
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut io = Io {
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
            read_attempt: None,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output: Output::Text,
            io: &mut io,
        };
        let run = |chat: &mut Chat, cx: &mut Context, line: &str| {
            let (shown, result) = capture(cx, |cx| chat.line(cx, line.into(), |_| unreachable!()));
            result.unwrap();
            shown
        };
        let exact = serde_json::to_string_pretty(&json!({
            "arguments": { "target": "api/settlements.ts", "response_mode": "full" },
            "result": related_screen_reply(),
        }))
        .unwrap();
        run(&mut chat, &mut cx, "/related api/settlements.ts");
        run(&mut chat, &mut cx, "/evidence add screen");
        let screen = Panels::evidence(&chat);
        assert_eq!(
            screen.body,
            "Include context: On\n1 in context · 0 removed (restorable)"
        );
        assert_eq!(screen.choices.len(), 1);
        assert_eq!(screen.choices[0].detail.matches("Related code").count(), 1);
        let line = run(&mut chat, &mut cx, "/context list");
        let evidence = run(&mut chat, &mut cx, "/evidence");
        for shown in [&screen.choices[0].detail, &line, &evidence] {
            for field in [
                "Related code",
                "Target: api/settlements.ts:12",
                "workers/payout.ts:28 · Calls the settlement queue",
                "Test candidate · tests/payout.test.ts",
                "2 more locations available.",
                &format!("Attachment text: {} UTF-8 bytes", exact.len()),
            ] {
                assert!(shown.contains(field), "{field} missing from {shown}");
            }
            for hidden in [
                "\"arguments\"",
                "response_mode",
                "fixture-revision",
                "related_code",
            ] {
                assert!(!shown.contains(hidden), "{hidden} leaked into {shown}");
            }
        }
        let export = temp.path().join("context.json");
        run(&mut chat, &mut cx, &format!("/export {}", export.display()));
        let exported: Value = serde_json::from_slice(&fs::read(export).unwrap()).unwrap();
        assert_eq!(exported[0]["original_text"], exact);
        assert_eq!(
            exported[0]["origin"]["screen_context"]["operation"],
            "related_code"
        );
        assert!(exported[0].get("summary").is_none());
        let TurnOutcome::Ready { request, receipt } =
            freeze_turn(&chat.draft, chat.draft.revision, packet_id).outcome
        else {
            panic!("The selected screen evidence must prepare");
        };
        let attachment: Value = serde_json::from_slice(request.attachment_bytes()).unwrap();
        assert_eq!(attachment["items"][0]["text"], exact);
        assert_eq!(
            receipt.attachment_bytes as usize,
            request.attachment_bytes().len()
        );
        let turn = serde_json::from_value(json!({
            "phase":"acknowledged","receipt":{
                "owner_id":cursor.owner_id,"process_owner_id":cursor.owner_id,
                "conversation_id":cursor.conversation_id,"click_id":cursor.click_id,
                "packet_id":packet_id,"packet_sha256":receipt.packet_sha256,"read_scope_id":chat.draft.read_scope_id,
                "adapter_id":"codex","adapter_version":"fixture","executable":"fixture",
                "destination":"Coastal Atlas review","intended_write_folder":null,"effective_edit_mode":"ask_before_editing",
                "history":{"kind":"fresh"},"turn_kind":"work","allow_subagents":false,"child_limit":0
            },
            "recording_address":{"index_id":INDEX,"session_id":cursor.owner_id},
            "vendor_session_id":null,"vendor_turn_id":null,"terminal_kind":null,"uncertain_reason":null,"stop_status":"running"
        })).unwrap();
        let review = Review {
            packet: request, receipt,
            read_binding: search::SearchBinding::read(&observation(Change::None)).unwrap(),
            binding: serde_json::from_value(json!({
                "adapter_id":"codex","adapter_version":"fixture","executable":"fixture","destination":"Coastal Atlas review",
                "working_directory":".","intended_write_folder":null,"history":{"kind":"fresh"},
                "turn_kind":"work","effective_edit_mode":"ask_before_editing","permission_revision":null
            })).unwrap(),
            allow_subagents: false, send_anyway: false, screen_context_scoring: None, evidence_warnings: vec![],
        };
        let mut activity = activity::TurnActivity::begin(&chat, &review, &turn).unwrap();
        let trail = serde_json::from_value(json!({
            "index_id":INDEX,"session_id":cursor.owner_id,"status":"empty","recording":"on","client_coverage":"supported",
            "supported_capture":"outline","disclosed_capture":"outline","events":[],"gaps":[],
            "summary":{"edited_locations":[],"test_receipt_event_ids":[]},"comparisons":[],"related_leads":[],
            "lead_coverage":"complete","next_cursor":null
        })).unwrap();
        let recorded = activity.project(&trail).unwrap();
        assert_eq!(
            recorded["packet_summary"],
            "Sent with this turn · 1 item · Related code (from the packet receipt)"
        );
        activity.output("The payout worker calls the settlement queue.");
        let active = activity.panels();
        assert!(!active.summary().contains("related_code"));

        run(
            &mut chat,
            &mut cx,
            "/evidence trim 1 | Calls the settlement queue",
        );
        let edited = run(&mut chat, &mut cx, "/context list");
        assert!(edited.contains("Attachment text: 26 UTF-8 bytes"));
        assert!(edited.contains("This screen attachment was edited."));
        assert!(
            !edited.contains("workers/payout.ts"),
            "Do not describe an edited excerpt as the full original read"
        );
        run(&mut chat, &mut cx, "/evidence original 1");
        assert!(run(&mut chat, &mut cx, "/context list").contains("workers/payout.ts"));
        run(&mut chat, &mut cx, "/evidence forget 1");
        assert!(chat.edits.screen_summaries.is_empty());
        assert!(stdout.is_empty(), "Line mode must not print JSON on stdout");
        (screen, active)
    });
    let (server, client) = tokio::join!(server, client);
    server?;
    Ok(client?)
}

#[tokio::test]
async fn console_screen_evidence_summarizes_the_read_and_preserves_export_and_sent_bytes()
-> anyhow::Result<()> {
    screen_evidence_fixture().await?;
    Ok(())
}

#[tokio::test]
async fn reopened_console_reads_the_exact_retained_trail() -> anyhow::Result<()> {
    const NEXT: &str = "native-trail-cursor";
    let temp = tempfile::tempdir()?;
    let control = temp.path().join("no-service");
    prepare_root(&control)?;
    let mut listener = Listener::bind(&endpoint(&control, "control")?)?;
    let (done, mut finished) = tokio::sync::oneshot::channel::<()>();
    let server = async move {
        let mut reads = Vec::new();
        loop {
            let mut stream = tokio::select! { _ = &mut finished => break, stream = listener.accept() => stream? };
            let wait = Duration::from_secs(4);
            let request: ControlRequest = read_message(&mut stream, wait).await?.unwrap();
            let body = match request.method {
                ControlMethod::ToolsCall {
                    tool,
                    selection,
                    arguments,
                    ..
                } => {
                    assert!(matches!(selection, ToolSelection::Window { window_id, .. }
                        if window_id == Incarnation::from_bytes([2; 16])));
                    let body = match (tool.as_str(), arguments.get("session")) {
                        ("trail_query", Some(value)) if value == SESSION => {
                            let mut result = trail_fixture();
                            if arguments["cursor"].is_null() {
                                result["result"]["next_cursor"] = json!(NEXT);
                            }
                            result
                        }
                        _ => panic!("Unexpected retained trail read: {tool}: {arguments:?}"),
                    };
                    reads.push((tool, arguments));
                    body
                }
                ControlMethod::WindowClose { .. } => Value::Null,
                other => panic!(
                    "Unexpected retained trail control: {}",
                    serde_json::to_value(other)?
                ),
            };
            let result = json!({"isError":false,"structuredContent":body});
            write_message(&mut stream, &ControlResponse::ToolResult { result }, wait).await?;
        }
        assert_eq!(reads.len(), 3);
        for (_, args) in &reads {
            assert_eq!(args["capture"], "full_text");
        }
        assert_eq!(reads[0].1["cursor"], Value::Null);
        assert_eq!(reads[1].1["cursor"], NEXT);
        assert_eq!(
            reads[2].1, reads[1].1,
            "exact scripted retrieval remains available"
        );
        Ok::<_, anyhow::Error>(())
    };
    let client = tokio::task::spawn_blocking(move || {
        let _done = done;
        let cursor = WorkbenchTurnCursor {
            owner_id: Incarnation::from_bytes([1; 16]),
            conversation_id: Incarnation::from_bytes([2; 16]),
            click_id: Incarnation::from_bytes([3; 16]),
            sequence: 1,
        };
        let mut chat =
            console_with_active_turn(temp.path(), &cursor, Incarnation::from_bytes([4; 16]));
        chat.active = None;
        assert!(chat.turn_activity.is_none());

        let mut stdin = std::io::empty();
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut io = Io {
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
            read_attempt: None,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output: Output::Json,
            io: &mut io,
        };
        let error = chat
            .line(&mut cx, "/trail".to_owned(), |_| unreachable!())
            .unwrap_err();
        assert_eq!(error.code, "workbench_recording_unavailable");
        assert!(
            error
                .message
                .contains("Open a saved activity record in Records")
        );
        chat.line(&mut cx, format!("/trail {SESSION}"), |_| unreachable!())
            .unwrap();
        assert_eq!(
            Panels::trail(String::new(), chat.trail_query.is_some()).choices[0].command,
            "/trail more"
        );
        chat.line(&mut cx, "/trail more".into(), |_| unreachable!())
            .unwrap();
        let exhausted = chat
            .line(&mut cx, "/trail more".into(), |_| unreachable!())
            .unwrap_err();
        assert!(exhausted.message.contains("There is no next page"));
        chat.line(
            &mut cx,
            format!("/trail {SESSION} {NEXT}"),
            |_| unreachable!(),
        )
        .unwrap();
        let results: Vec<Value> = String::from_utf8(stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(results.len(), 3);
        assert_eq!(
            results[0]["structuredContent"]["result"]["next_cursor"],
            NEXT
        );
        assert_eq!(
            results[0]["structuredContent"]["result"]["session_id"],
            SESSION
        );
        assert_eq!(
            results[1]["structuredContent"]["result"]["events"][0]["row"]["event"]["statement_text"],
            "retained answer"
        );
        let witness = &results[1]["structuredContent"]["result"]["events"][1]["row"]["event"];
        assert_eq!(witness["tool"], "find_code");
        assert_eq!(witness["citations"][0]["source_relative_path"], "payout.py");
        let summary = String::from_utf8(stderr).unwrap();
        assert!(summary.contains("Agent statement · retained answer"));
        assert!(summary.contains("Read indexed code · payout.py"));
        assert!(summary.contains("Event 3 · Command timed out"));
        assert!(summary.contains("Event 5 withheld · the recording has expired"));
        assert!(summary.contains("Affected items: 2. Individual details were not recorded."));
        assert!(summary.contains("Load more recorded activity with /trail more."));
        assert!(
            !summary.contains(NEXT)
                && !summary.contains(SESSION)
                && !summary.contains(&"55".repeat(16))
        );
        drop(chat);
    });
    let (server, client) = tokio::join!(server, client);
    client?;
    server
}

#[tokio::test]
async fn named_transfer_uses_the_reviewed_record_snapshot_and_cancellable_import()
-> anyhow::Result<()> {
    use airk_core::workbench_records::{
        RecordClass,
        transfer::owner::{ProjectTransfer, Request as RecordRequest},
    };
    let temp = tempfile::tempdir()?;
    let control = temp.path().join("no-service");
    prepare_root(&control)?;
    let mut listener = Listener::bind(&endpoint(&control, "control")?)?;
    let (done, mut finished) = tokio::sync::oneshot::channel::<()>();
    let server = async move {
        let mut observed = Vec::new();
        let review = Incarnation::from_bytes([8; 16]);
        loop {
            let mut stream = tokio::select! { _ = &mut finished => break, stream = listener.accept() => stream? };
            let wait = Duration::from_secs(4);
            let incoming: ControlRequest = read_message(&mut stream, wait).await?.unwrap();
            let result = match incoming.method {
                ControlMethod::WorkbenchRecordsOwner {
                    request: RecordRequest::ProjectTransfer { scope, request },
                } => {
                    assert_eq!(scope.project.to_string(), PROJECT);
                    assert_eq!(scope.selection.index_ids[0].to_string(), INDEX);
                    assert_eq!(scope.window.unwrap().id, Incarnation::from_bytes([2; 16]));
                    match *request {
                        ProjectTransfer::PreviewExport {
                            class: RecordClass::SavedQuery,
                        } => {
                            observed.push("preview export");
                            json!({"status":"previewed","items":[{
                                "index_id":INDEX,"class":"saved_query","kind":"record","id":"66".repeat(16),
                                "snapshot":"aa".repeat(32),"title":"Settlements","status":"retained","decision_owner":null,
                                "citations":[],"source":null
                            }]})
                        }
                        ProjectTransfer::Export {
                            record: Some(record),
                            output,
                            classes,
                            archive_origin: None,
                        } => {
                            assert_eq!(output.file_name().unwrap(), "settlements.airk");
                            assert_eq!(classes, [RecordClass::SavedQuery]);
                            assert_eq!(record.id.to_string(), "66".repeat(16));
                            assert_eq!(record.snapshot.to_string(), "aa".repeat(32));
                            observed.push("export");
                            json!({"status":"exported","omitted_count":1,"unbundled_references":[]})
                        }
                        ProjectTransfer::PreviewImport {
                            input,
                            classes,
                            mappings,
                        } => {
                            assert_eq!(input.file_name().unwrap(), "settlements.airk");
                            assert_eq!(classes, [RecordClass::SavedQuery]);
                            assert!(mappings.is_empty());
                            observed.push("preview import");
                            json!({"status":"previewed","review":review,"plan":{"items":[{"outcome":"imported"}]}})
                        }
                        ProjectTransfer::ApplyImport {
                            input,
                            review: received,
                            mappings,
                        } => {
                            assert_eq!(input.file_name().unwrap(), "settlements.airk");
                            assert_eq!(received, review);
                            assert!(mappings.is_empty());
                            observed.push("apply import");
                            json!({"status":"applied","result":{"items":[{"outcome":"imported"}]}})
                        }
                        other => panic!("Unexpected transfer: {other:?}"),
                    }
                }
                ControlMethod::WindowClose { .. } => Value::Null,
                other => panic!(
                    "Unexpected transfer control: {}",
                    serde_json::to_value(other)?
                ),
            };
            write_message(
                &mut stream,
                &ControlResponse::WorkbenchRecords { result },
                wait,
            )
            .await?;
        }
        assert_eq!(
            observed,
            [
                "preview export",
                "export",
                "preview import",
                "preview import",
                "apply import"
            ]
        );
        Ok::<_, anyhow::Error>(())
    };
    let client = tokio::task::spawn_blocking(move || {
        let _done = done;
        let cursor = WorkbenchTurnCursor {
            owner_id: Incarnation::from_bytes([1; 16]),
            conversation_id: Incarnation::from_bytes([2; 16]),
            click_id: Incarnation::from_bytes([3; 16]),
            sequence: 1,
        };
        let mut chat =
            console_with_active_turn(temp.path(), &cursor, Incarnation::from_bytes([4; 16]));
        chat.active = None;
        chat.indexes = vec![INDEX.parse().unwrap()];
        chat.scope.fixture_grant(
            WindowScopeSelection {
                namespace: Incarnation::from_bytes([9; 16]),
                expected_catalog_revision: CatalogRevision::INITIAL,
                index_ids: chat.indexes.clone(),
                project_ids: vec![chat.project.id],
            },
            chat.draft.read_scope_id,
        );
        let mut stdin = std::io::empty();
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut io = Io {
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
            read_attempt: None,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output: Output::Text,
            io: &mut io,
        };
        for command in [
            "/transfer export 8",
            "/transfer save 1 | settlements.airk",
            "/transfer import 8 | settlements.airk",
            "/transfer cancel",
        ] {
            chat.line(&mut cx, command.to_owned(), |_| unreachable!())
                .unwrap();
        }
        assert!(
            chat.line(&mut cx, "/transfer confirm".to_owned(), |_| unreachable!())
                .is_err()
        );
        for command in ["/transfer import 8 | settlements.airk", "/transfer confirm"] {
            chat.line(&mut cx, command.to_owned(), |_| unreachable!())
                .unwrap();
        }
        assert!(stdout.is_empty());
        let summary = String::from_utf8(stderr).unwrap();
        assert!(summary.contains("1. Settlements"));
        assert!(summary.contains("Omissions: 1"));
        assert!(summary.contains("Exported record · Settlements"));
        assert!(summary.contains("Additional omissions: 1 · Individual details were not recorded"));
        assert!(summary.contains("Record transfer cancelled."));
        assert!(summary.contains("Imported records: 1"));
        assert!(!summary.contains(INDEX) && !summary.contains(&"66".repeat(16)));
    });
    let (server, client) = tokio::join!(server, client);
    client?;
    server
}

async fn management_return_after_change(released: bool) -> anyhow::Result<()> {
    const OTHER: &str = "idx_44444444444444444444444444444444";
    let temp = tempfile::tempdir()?;
    let control = temp.path().join("no-service");
    prepare_root(&control)?;
    let mut listener = Listener::bind(&endpoint(&control, "control")?)?;
    let (done, mut finished) = tokio::sync::oneshot::channel::<()>();
    let server = async move {
        let mut reads = 0;
        loop {
            let mut stream = tokio::select! { _ = &mut finished => break, stream = listener.accept() => stream? };
            let wait = Duration::from_secs(4);
            let request: ControlRequest = read_message(&mut stream, wait).await?.unwrap();
            let result = match request.method {
                ControlMethod::ToolsCall {
                    tool,
                    selection,
                    arguments,
                    ..
                } => {
                    assert_eq!(tool, "airk_status", "No automatic query replay");
                    assert!(
                        matches!(selection, ToolSelection::Window { window_id, .. } if window_id == Incarnation::from_bytes([2;16]))
                    );
                    assert_eq!(arguments["index_ids"], json!([INDEX, OTHER]));
                    reads += 1;
                    let mut observed = observation(Change::None);
                    if reads == 1 {
                        observed["selection"]["index_ids"] = json!([INDEX, OTHER]);
                        observed["publication_vector"]["members"]
                            .as_array_mut()
                            .unwrap()
                            .push(json!({"index_id":OTHER,"publication":null}));
                    }
                    if reads == 2 && released {
                        json!({"isError":true,"structuredContent":{"error":{"code":"window_scope_required","message":"The grant was released."}}})
                    } else {
                        json!({"isError":false,"structuredContent":observed})
                    }
                }
                ControlMethod::WindowClose { .. } | ControlMethod::WorkbenchScoring { .. } => {
                    Value::Null
                }
                other => panic!(
                    "Unexpected replacement grant, window or project read: {}",
                    serde_json::to_value(other)?
                ),
            };
            write_message(&mut stream, &ControlResponse::ToolResult { result }, wait).await?;
        }
        assert_eq!(reads, 2);
        Ok::<_, anyhow::Error>(())
    };
    let client = tokio::task::spawn_blocking(move || {
        let _done = done;
        let cursor = WorkbenchTurnCursor {
            owner_id: Incarnation::from_bytes([1; 16]),
            conversation_id: Incarnation::from_bytes([2; 16]),
            click_id: Incarnation::from_bytes([3; 16]),
            sequence: 1,
        };
        let mut chat =
            console_with_active_turn(temp.path(), &cursor, Incarnation::from_bytes([4; 16]));
        chat.scope.fixture_grant(
            WindowScopeSelection {
                namespace: Incarnation::from_bytes([9; 16]),
                expected_catalog_revision: CatalogRevision::INITIAL,
                index_ids: vec![INDEX.parse().unwrap(), OTHER.parse().unwrap()],
                project_ids: vec![PROJECT.parse().unwrap()],
            },
            chat.draft.read_scope_id,
        );
        chat.search.binding = Some(chat.scope.search_binding().unwrap());
        chat.search.query = "settlement date".into();
        let options = Selection {
            control: Some(control),
            project: None,
            catalog_project: None,
            root: temp.path().to_owned(),
            root_explicit: true,
            data_dir: None,
            collection: "fixture".into(),
            collection_explicit: true,
        };
        let error = chat.reacquire_after_management(&options).unwrap_err();
        assert_eq!(error.code, "workbench_scope_changed");
        assert_eq!(chat.search.query, "settlement date");
    });
    let (server, client) = tokio::join!(server, client);
    server?;
    client?;
    Ok(())
}

#[tokio::test]
async fn management_return_refuses_released_grant_before_window_or_query_replay()
-> anyhow::Result<()> {
    management_return_after_change(true).await
}

#[tokio::test]
async fn management_return_refuses_narrower_grant_before_window_or_query_replay()
-> anyhow::Result<()> {
    management_return_after_change(false).await
}

#[test]
fn transient_member_failure_refuses_the_binding_and_names_the_observed_reason() {
    let published = observation(Change::None);
    let mut unavailable = observation(Change::Unobserved);
    unavailable["members"][0]["result"] = json!({"structuredContent":{
        "error":{"code":"member_deadline_exhausted","message":"private detail"}}});
    let before = super::super::search::SearchBinding::read(&published).unwrap();
    let after = super::super::search::SearchBinding::read(&unavailable).unwrap();
    for reason in [
        before.verify(&after).unwrap_err(),
        after.verify(&before).unwrap_err(),
    ] {
        assert_eq!(reason.code, "workbench_publication_unverified");
        assert!(reason.retryable);
        assert!(reason.message.contains("member deadline exhausted"));
        assert!(!reason.message.contains("private detail"));
    }
}

#[test]
fn receipt_summary_is_separate_from_empty_withheld_and_continuation_pages() {
    let owner = Incarnation::from_bytes([1; 16]);
    let conversation = Incarnation::from_bytes([2; 16]);
    let click = Incarnation::from_bytes([3; 16]);
    let packet_id = Incarnation::from_bytes([4; 16]);
    let cursor = WorkbenchTurnCursor {
        owner_id: owner,
        conversation_id: conversation,
        click_id: click,
        sequence: 1,
    };
    let sandbox = tempfile::tempdir().unwrap();
    let mut chat = console_with_active_turn(sandbox.path(), &cursor, packet_id);
    chat.draft.attachment_budget_bytes = None;
    let TurnOutcome::Ready { request, receipt } =
        freeze_turn(&chat.draft, chat.draft.revision, packet_id).outcome
    else {
        panic!("Expected an empty reviewed packet");
    };
    let review = Review { packet:request, receipt,
        read_binding:search::SearchBinding::read(&observation(Change::None)).unwrap(),
        binding:serde_json::from_value(json!({"adapter_id":"codex","adapter_version":"fixture","executable":"fixture",
            "destination":"Fixture","working_directory":".","intended_write_folder":null,"history":{"kind":"fresh"},
            "turn_kind":"work","effective_edit_mode":"ask_before_editing","permission_revision":null})).unwrap(),
        allow_subagents: false, send_anyway: false, screen_context_scoring: None, evidence_warnings: vec![] };
    let receipt = json!({"owner_id":owner,"process_owner_id":owner,"conversation_id":conversation,"click_id":click,
        "packet_id":packet_id,"packet_sha256":review.receipt.packet_sha256,"read_scope_id":chat.draft.read_scope_id,
        "adapter_id":"codex","adapter_version":"fixture","executable":"fixture","destination":"Fixture",
        "intended_write_folder":null,"effective_edit_mode":"ask_before_editing","history":{"kind":"fresh"},
        "turn_kind":"work","allow_subagents":false,"child_limit":0});
    let turn = json!({"phase":"acknowledged","receipt":receipt,"recording_address":{"index_id":INDEX,"session_id":owner},
        "vendor_session_id":null,"vendor_turn_id":null,"terminal_kind":null,"uncertain_reason":null,"stop_status":"running"});
    let snapshot = serde_json::from_value(turn.clone()).unwrap();
    let mut activity = activity::TurnActivity::begin(&chat, &review, &snapshot).unwrap();
    let mut page = json!({"index_id":INDEX,"session_id":owner,"status":"empty","recording":"on","client_coverage":"supported",
        "supported_capture":"outline","disclosed_capture":"outline","events":[],"gaps":[],"summary":{"edited_locations":[],
        "test_receipt_event_ids":[]},"comparisons":[],"related_leads":[],"lead_coverage":"complete","next_cursor":null});
    for stage in 0..3 {
        if stage == 1 {
            page["unavailable"] = json!([{"sequence":1,"turn_id":click,"reason":"out_of_scope"}]);
        }
        if stage == 2 {
            page["next_cursor"] = json!("following-page");
        }
        let projected = activity
            .project(&serde_json::from_value(page.clone()).unwrap())
            .unwrap();
        assert_eq!(projected["events"], json!([]));
        assert_eq!(
            projected["packet_summary"],
            "Sent with this turn · 0 items (from the packet receipt)"
        );
        let lines = activity.panel_lines();
        assert!(lines.iter().all(|line| line.badge.is_none()));
        assert_eq!(&lines[1].text, "Recorded tool activity");
        assert_eq!(&lines[2].text, "No recorded activity");
    }
    let continuation = activity.request("more").unwrap().unwrap();
    assert_eq!(continuation.cursor.as_deref(), Some("following-page"));
    assert_eq!(continuation.recording_index.unwrap().to_string(), INDEX);
    let request = serde_json::to_value(&continuation).unwrap();
    assert_eq!(request["session"], json!(owner));
    assert_eq!(request["capture"], "outline");
    let panels = activity.panels();
    assert_eq!(panels.choices[0].label, "Load more");
    assert_eq!(panels.choices[0].command, "/turn-activity more");
    assert!(!panels.summary().contains("following-page"));
    let publication =
        observation(Change::None)["ranking"][0]["origin"]["publication"]["token"].clone();
    let row = json!({"schema":"airk.workbench.trail-event/1","id":packet_id,"index_id":INDEX,
        "session_id":owner,"turn_id":click,"sequence":1,"observed_at_ms":1,"saved_at_ms":1,
        "witness":{"kind":"client_hook","client":"codex","observation_id":null},
        "status":"observed","capture":"outline","publication":publication,"gaps":[],
        "retention":{"mode":"until_removed","expires_at_ms":null},
        "event":{"kind":"file_action","action":"read","source":{"index_id":INDEX,
            "source_root_id":"src_33333333333333333333333333333333","source_relative_path":"api/relationship.ts",
            "publication":publication,"content_sha256":null,"lines":null}}});
    page["status"] = json!("found");
    page["unavailable"] = json!([]);
    page["next_cursor"] = Value::Null;
    for (native, advisory, badge) in [
        ("current", "idx_44444444444444444444444444444444", false),
        (
            "could_not_verify",
            "idx_44444444444444444444444444444444",
            true,
        ),
        ("current", INDEX, true),
    ] {
        page["events"] = json!([{"row":row,"disclosed_capture":"outline","withheld_text":false,"snapshot_status":native}]);
        activity.unverified = [advisory.parse().unwrap()].into();
        let projected = activity
            .project(&serde_json::from_value(page.clone()).unwrap())
            .unwrap();
        assert_eq!(projected["events"], page["events"]);
        let lines = activity.panel_lines();
        let witnessed: Vec<_> = lines.iter().filter(|line| line.badge.is_some()).collect();
        assert_eq!(witnessed.len(), 1);
        assert_eq!(witnessed[0].badge, Some("Client reported"));
        assert!(witnessed[0].text.contains("api/relationship.ts"));
        assert_eq!(witnessed[0].could_not_verify, badge);
    }
    let decision_id = "ab".repeat(16);
    let mut prompt = row.clone();
    prompt["schema"] = json!("airk.workbench.trail-event/5");
    prompt["publication"] = Value::Null;
    prompt["gaps"] = json!([{"kind":"revision_unavailable","count":null}]);
    prompt["witness"] =
        json!({"kind":"workbench_host","client":"codex","observation_id":packet_id});
    prompt["event"] = json!({"kind":"agent_decision","decision_id":decision_id,
        "decision":{"stage":"prompt","text":null,"choices":["allow","deny"],"labels":null}});
    let mut answer = prompt.clone();
    answer["sequence"] = json!(2);
    answer["id"] = json!(conversation);
    answer["witness"]["observation_id"] = json!(conversation);
    answer["event"]["decision"] =
        json!({"stage":"resolved","answer":"allow","outcome":"unresolved"});
    page["events"] = json!([
        {"row":prompt,"disclosed_capture":"outline","withheld_text":false},
        {"row":answer,"disclosed_capture":"outline","withheld_text":false}
    ]);
    activity
        .project(&serde_json::from_value(page).unwrap())
        .unwrap();
    let shown = activity.panels().summary();
    assert!(shown.contains("Permission requested · Allow / Deny"));
    assert!(shown.contains("Permission decision · Allow · Delivery could not be confirmed"));
    assert!(!shown.contains(&decision_id));
    assert!(activity.request("more").is_err());
    for (field, value) in [
        ("owner_id", json!(packet_id)),
        ("click_id", json!(owner)),
        ("conversation_id", json!(owner)),
        ("packet_id", json!(owner)),
        ("packet_sha256", json!("dd".repeat(32))),
        ("read_scope_id", json!("ee".repeat(32))),
    ] {
        let mut other = turn.clone();
        other["receipt"][field] = value;
        let other = serde_json::from_value(other).unwrap();
        assert!(
            activity::TurnActivity::begin(&chat, &review, &other).is_err(),
            "{field}"
        );
    }
}

#[test]
fn console_context_scoring_labels_ranked_and_ordinary_items_without_ids() {
    use airk_core::workbench_packet::ScreenOperation;
    let scope = "cc".repeat(32).parse().unwrap();
    let evidence = [
        EvidenceDraft::screen(
            "a".repeat(32).parse().unwrap(),
            ScreenOperation::SessionMap,
            scope,
            "Component relationships".into(),
        )
        .unwrap(),
        EvidenceDraft::screen(
            "b".repeat(32).parse().unwrap(),
            ScreenOperation::RelatedCode,
            scope,
            "Nearby code".into(),
        )
        .unwrap(),
    ];
    let selection = serde_json::from_value(json!({
        "ordinary_selected_item_ids": ["a".repeat(32)],
        "scoring": {"state":"scored", "ranked_item_ids":["b".repeat(32), "a".repeat(32)],
            "ordinary_count":3, "eligible_count":3, "profile_sha256":"c".repeat(64),
            "truncated":[{"item_id":"b".repeat(32), "scored_passage_tokens":300}]}
    }))
    .unwrap();
    assert_eq!(
        context_scoring_text(&selection, &evidence),
        "Scored 2 of 3 eligible screen items, in relevance order: Related code, Session map. Scored 2 of the first 3 screen items before the time limit; the rest are unscored. Long passages were scored on their first tokens: Related code (300 tokens).\nUnscored selection: Session map."
    );
    let selection = ContextSelection {
        scoring: ContextScoring::Ordinary {
            reason: airk_core::workbench_scoring::ReadRefusal::TimedOut,
        },
        ordinary_selected_item_ids: selection.ordinary_selected_item_ids,
    };
    assert_eq!(
        context_scoring_text(&selection, &evidence),
        "Using the unscored selection because local scoring reached its time or work limit.\nUnscored selection: Session map."
    );
}

#[tokio::test]
async fn cut_attachment_restores_the_matching_line_from_the_same_publication() -> anyhow::Result<()>
{
    exercise(Change::None, "/cut-range").await?;
    exercise(Change::None, "/cut-range-expired").await?;
    exercise(Change::None, "/cut-range-over-budget").await?;
    exercise(Change::None, "/cut-range-foreign-root").await?;
    exercise(Change::None, "/cut-range-packet-budget").await
}

/// An indexed passage can begin or end inside a line, and then no mark says so (UT-045).
#[tokio::test]
async fn an_unmarked_passage_is_attached_as_complete_lines_or_says_what_is_missing()
-> anyhow::Result<()> {
    exercise(Change::None, "/cut-range-unmarked").await?;
    exercise(Change::None, "/cut-range-unmarked-expired").await?;
    exercise(Change::None, "/cut-range-unmarked-short-expired").await
}

#[test]
fn cut_passage_attachment_cites_only_its_complete_source_lines() {
    let page = search::SearchPage::read("settlement", &observation(Change::None)).unwrap();
    let mut passage = page.passages.into_iter().next().unwrap();
    passage.hit.citation.start_line = 52;
    passage.hit.citation.end_line = 55;
    passage.hit.text = "partial first\r\ncomplete one\r\ncomplete two\r\npartial last".into();
    passage.hit.truncated = true;
    let item = passage
        .complete_lines(Incarnation::from_bytes([29; 16]))
        .unwrap();
    let lines = item.lines.as_ref().expect("complete interior source lines");
    assert_eq!((lines.first, lines.last), (53, 54));
    assert_eq!(
        item.reviewed_excerpt().unwrap(),
        "complete one\r\ncomplete two\r\n"
    );
    let label = views::attachment_evidence_label(&item);
    assert!(label.contains("Lines 53–54"));
    assert!(label.contains("Trimmed to 28 bytes"));

    passage.hit.text = "only part of one line".into();
    assert!(matches!(
        passage.complete_lines(Incarnation::from_bytes([29; 16])),
        Err(error) if error.code == "workbench_excerpt_has_no_complete_lines"
    ));
}

#[test]
fn console_search_numbers_excerpts_in_display_order() {
    let mut source = observation(Change::None);
    let mut other = source["members"][0]["result"]["hits"][0].clone();
    other["text"] = json!("A second excerpt");
    source["members"][0]["result"]["hits"]
        .as_array_mut()
        .unwrap()
        .push(other);
    let mut row = source["ranking"][0].clone();
    row["result_pointer"] = json!("/members/0/result/hits/1");
    source["ranking"].as_array_mut().unwrap().push(row);
    let load = || search::SearchPage::read("settlement", &source).unwrap();
    let mut result = json!({"_meta":{"airk.workbench.search-scoring/1":{
        "scope":source["selection"]["selection"],"state":"scored","availability":"verified",
        "ordinary_count":2,"eligible_count":2,"profile_sha256":"a".repeat(64),
        "scored":[{"ordinary_rank":2,"score":0.9,"scored_passage_tokens":480},{"ordinary_rank":1,"score":0.1}]
    }}});
    let page = load().with_scoring(&result).unwrap();
    assert_eq!(page.display_positions(), vec![1, 0]);
    assert_eq!(page.passage("1").unwrap().hit.text, "A second excerpt");
    assert!(page.summary().lines().any(|line| line.starts_with("1  ")));
    assert_eq!(
        page.passage("2").unwrap().hit.text,
        page.passages[0].hit.text
    );
    assert!(
        page.summary()
            .contains("Long passages were scored on their first tokens: passage 1 (480 tokens).")
    );
    // The time limit ended scoring after the first of two eligible passages.
    let mut early = result.clone();
    early["_meta"]["airk.workbench.search-scoring/1"]["scored"] =
        json!([{"ordinary_rank":1,"score":0.4}]);
    let stopped = load().with_scoring(&early).unwrap();
    assert_eq!(stopped.display_positions(), vec![0, 1]);
    assert!(stopped.summary().contains(
        "Scored 1 of the first 2 results before the time limit; the rest are in ordinary order."
    ));
    // The eligible count must account for both passages.
    early["_meta"]["airk.workbench.search-scoring/1"]["eligible_count"] = json!(1);
    assert!(load().with_scoring(&early).is_none());
    let view = views::Panels::search(&page, &Default::default());
    assert_eq!(view.choices[0].command, "/excerpt 1");
    assert_eq!(view.choices[1].command, "/excerpt 2");
    assert!(
        !page
            .summary()
            .contains("Passage numbers refer to ordinary order")
    );
    result["_meta"]["airk.workbench.search-scoring/1"] = json!({
        "state":"ordinary","reason":"timed_out","scope":source["selection"]["selection"]
    });
    let page = load().with_scoring(&result).unwrap();
    assert_eq!(page.display_positions(), vec![0, 1]);
    assert!(
        page.summary()
            .contains("Showing ordinary order because local scoring missed its deadline")
    );
    result["_meta"]["airk.workbench.search-scoring/1"]["scope"]["catalog_revision"] = json!(999);
    assert!(load().with_scoring(&result).is_none());
}

#[test]
fn queued_numbered_passage_commands_require_the_current_search_display() {
    for command in ["/excerpt 3", "/evidence add 3", "/read-document 3"] {
        assert!(check_numbered_search_command(command, false).is_ok());
        assert_eq!(
            check_numbered_search_command(command, true)
                .unwrap_err()
                .code,
            "workbench_search_page_changed"
        );
    }
    for command in [
        "/search 3",
        "/read-document src/main.rs",
        "/evidence remove 3",
    ] {
        assert!(check_numbered_search_command(command, true).is_ok());
    }
}

#[test]
fn console_search_accepts_ten_scored_candidates_and_rejects_eleven() {
    let mut source = observation(Change::None);
    let hit = source["members"][0]["result"]["hits"][0].clone();
    let rank = source["ranking"][0].clone();
    for position in 1..12 {
        source["members"][0]["result"]["hits"]
            .as_array_mut()
            .unwrap()
            .push(hit.clone());
        let mut row = rank.clone();
        row["result_pointer"] = json!(format!("/members/0/result/hits/{position}"));
        source["ranking"].as_array_mut().unwrap().push(row);
    }
    let load = || search::SearchPage::read("settlement", &source).unwrap();
    let scores = |count: u32| {
        (1..=count)
            .rev()
            .map(|rank| json!({"ordinary_rank":rank,"score":f64::from(rank) / 12.0}))
            .collect::<Vec<_>>()
    };
    let key = "airk.workbench.search-scoring/1";
    let mut result = json!({"_meta":{(key):{
        "scope":source["selection"]["selection"],"state":"scored","availability":"verified",
        "ordinary_count":12,"eligible_count":10,"profile_sha256":"a".repeat(64),
        "scored":scores(10)
    }}});
    let page = load().with_scoring(&result).unwrap();
    assert_eq!(
        page.display_positions(),
        [9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 10, 11]
    );

    result["_meta"][key]["scored"] = json!(scores(11));
    assert!(load().with_scoring(&result).is_none());
    result["_meta"][key]["eligible_count"] = json!(11);
    assert!(load().with_scoring(&result).is_none());
}

#[tokio::test]
async fn numbered_record_opens_the_listed_index_in_a_multi_index_console() -> anyhow::Result<()> {
    const OTHER: &str = "idx_99999999999999999999999999999999";
    let temp = tempfile::tempdir()?;
    let control = temp.path().join("no-service");
    prepare_root(&control)?;
    let mut listener = Listener::bind(&endpoint(&control, "control")?)?;
    let (done, mut finished) = tokio::sync::oneshot::channel::<()>();
    let reference = json!({"class":"saved_query","id":"ab".repeat(16)});
    let server = async move {
        let original = Incarnation::from_bytes([2; 16]);
        let narrowed = Incarnation::from_bytes([6; 16]);
        let lease = airk_core::service::WindowLease::from_bytes([7; 32]);
        let mut seen = Vec::new();
        loop {
            let mut stream = tokio::select! {
                _ = &mut finished => break,
                stream = listener.accept() => stream?,
            };
            let wait = Duration::from_secs(4);
            let request: ControlRequest = read_message(&mut stream, wait).await?.unwrap();
            let row = json!({"title":"The selected saved search","decision_owner":null,
                "citations":[],"locator":null,"full_text":null});
            let response = match request.method {
                ControlMethod::ToolsCall {
                    tool,
                    selection:
                        ToolSelection::Window {
                            window_id,
                            lease: active,
                        },
                    arguments,
                    ..
                } => {
                    let body = match tool.as_str() {
                        "airk_query_scope" => {
                            assert_eq!(window_id, original);
                            let mut selection = observation(Change::None)["selection"].clone();
                            selection["index_ids"] = json!([INDEX, OTHER]);
                            json!({"schema":"airk.query-scope/1","view":"indexes","selection":selection})
                        }
                        "read_work"
                            if arguments.get("view").and_then(Value::as_str)
                                == Some("project_list") =>
                        {
                            assert_eq!(window_id, original);
                            seen.push("list");
                            json!({"schema":"airk.workbench.read-work-list/2","result":{
                                "project_id":PROJECT,"disclosure":"titles_only","next_cursor":null,
                                "records":[{"status":"found","index_id":OTHER,"ref":reference,
                                    "owner":null,"saved_at_ms":1797325920000u64,"record":row}]
                            }})
                        }
                        "read_work" => {
                            assert_eq!(window_id, narrowed);
                            assert_eq!(active, lease);
                            assert_eq!(Value::Object(arguments), json!({"ref":reference}));
                            seen.push("detail");
                            json!({"schema":"airk.workbench.read-work/1","result":{
                                "status":"found","view":"detail","ref":reference,"disclosure":"titles_only",
                                "record":row,"references":[],"next_cursor":null
                            }})
                        }
                        _ => anyhow::bail!("unexpected tool {tool}"),
                    };
                    ControlResponse::ToolResult {
                        result: json!({"isError":false,"structuredContent":body}),
                    }
                }
                ControlMethod::WindowOpen { .. } => ControlResponse::WindowOpened {
                    window_id: narrowed,
                    lease: lease.clone(),
                    ttl_ms: 30000,
                    service_instance: Incarnation::from_bytes([1; 16]),
                },
                ControlMethod::WindowScopeGrant {
                    window_id,
                    selection,
                    lease: active,
                } => {
                    assert_eq!(window_id, narrowed);
                    assert_eq!(active, lease);
                    assert_eq!(selection.project_ids[0].to_string(), PROJECT);
                    assert_eq!(selection.index_ids, vec![OTHER.parse()?]);
                    ControlResponse::WindowScopeGranted {
                        scope_identity: Sha256Digest::from_bytes([8; 32]),
                        catalog_revision: selection.expected_catalog_revision,
                        expires_at_ms: 30000,
                    }
                }
                ControlMethod::WindowClose { window_id, .. } => {
                    if window_id == narrowed {
                        seen.push("close detail");
                    }
                    ControlResponse::WindowClosed {}
                }
                other => anyhow::bail!(
                    "unexpected record request: {}",
                    serde_json::to_string(&other)?
                ),
            };
            write_message(&mut stream, &response, wait).await?;
        }
        anyhow::ensure!(
            seen == ["list", "detail", "close detail"],
            "unexpected reads: {seen:?}"
        );
        Ok::<(), anyhow::Error>(())
    };
    let client = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let cursor = WorkbenchTurnCursor {
            owner_id: Incarnation::from_bytes([1; 16]),
            conversation_id: Incarnation::from_bytes([2; 16]),
            click_id: Incarnation::from_bytes([3; 16]),
            sequence: 1,
        };
        let mut chat =
            console_with_active_turn(temp.path(), &cursor, Incarnation::from_bytes([4; 16]));
        chat.active = None;
        chat.indexes = vec![INDEX.parse()?, OTHER.parse()?];
        let observed: SelectedScopeObservation =
            serde_json::from_value(observation(Change::None)["selection"].clone())?;
        chat.scope.fixture_grant(
            WindowScopeSelection {
                namespace: Incarnation::from_bytes([1; 16]),
                expected_catalog_revision: observed.selection.catalog_revision,
                index_ids: chat.indexes.clone(),
                project_ids: vec![PROJECT.parse()?],
            },
            observed.selection.scope_identity,
        );
        let mut stdin = std::io::empty();
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut io = Io {
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
            read_attempt: None,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output: Output::Text,
            io: &mut io,
        };
        chat.line(&mut cx, "/records".into(), |_| unreachable!())
            .map_err(|e| anyhow::anyhow!("{}", e.message))?;
        chat.line(&mut cx, "/record 1".into(), |_| unreachable!())
            .map_err(|e| anyhow::anyhow!("{}", e.message))?;
        assert!(String::from_utf8(stderr)?.contains("The selected saved search"));
        drop(chat);
        let _ = done.send(());
        Ok(())
    });
    let (server, client) = tokio::join!(server, client);
    server?;
    client?
}
