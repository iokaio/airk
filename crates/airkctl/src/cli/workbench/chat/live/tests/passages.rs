// SPDX-License-Identifier: Apache-2.0
//! Exercise the normal console commands over an isolated I1 control endpoint.
use super::*;
use airk_core::{
    evidence::RevisionEnvelope,
    identity::{RevisionToken, Sha256Digest},
    index_catalog::CatalogRevision,
    service::{
        ControlMethod, ControlRequest, ControlResponse, ToolSelection, WindowScopeSelection,
    },
    workbench_packet::{TurnOutcome, freeze_turn},
};
use airk_ipc::endpoint::{Listener, endpoint, prepare_root, read_message, write_message};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy)]
enum Change {
    None,
    Scope,
    Publication,
}

const PROJECT: &str = "prj_11111111111111111111111111111111";
const INDEX: &str = "idx_22222222222222222222222222222222";

fn observation(change: Change) -> Value {
    let changed_scope = matches!(change, Change::Scope);
    let generation = if matches!(change, Change::Publication) {
        2
    } else {
        1
    };
    let publication = RevisionEnvelope::new(
        "fixture".into(),
        RevisionToken {
            incarnation: Incarnation::from_bytes([7; 16]),
            generation,
            revision: Sha256Digest::from_bytes([generation as u8; 32]),
        },
    );
    let origin = json!({"index_id":INDEX, "source_root_id":"src_33333333333333333333333333333333",
        "project_ids":[PROJECT], "source_relative_path":"api/relationship.ts", "publication":publication});
    let hit = json!({"citation":{"path":"api/relationship.ts","content_hash":"cc".repeat(32),
        "start_line":1,"end_line":1,"location":{"Lines":{"start":1,"end":1}}},
        "text":"ledger.lookup('settlement')", "truncated":false});
    let admitted = if changed_scope { "ac" } else { "ab" }.repeat(32);
    json!({"schema":"airk.combined-read/1","selection":{"identity":"ad".repeat(32),"project_ids":[PROJECT],
        "index_ids":[INDEX],"member_availability":"report","selection":{"owner":"window",
        "catalog_revision":if changed_scope {2} else {1},"scope_identity":admitted}},
        "publication_vector":{"authority":"ad".repeat(32),"observed_from_unix_ms":1,"observed_to_unix_ms":2,
        "members":[{"index_id":INDEX,"publication":publication}]},
        "members":[{"index_id":INDEX,"outcome":"complete","is_error":false,"result":{"hits":[hit]}}],
        "ranking":[{"index_id":INDEX,"origin":origin,"result_pointer":"/members/0/result/hits/0"}],
        "cursor":"fixture-continuation"})
}

// Use the real window lease, selector encoding and normal I1 client. Only the
// service's publication and scope observations are controlled by this fixture.
async fn exercise(change: Change, command: &'static str) -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    let control = temp.path().join("no-service");
    prepare_root(&control)?;
    let mut listener = Listener::bind(&endpoint(&control, "control")?)?;
    let head = Arc::new(Mutex::new(Change::None));
    let live = head.clone();
    let (done, mut finished) = tokio::sync::oneshot::channel::<()>();
    let serve = async move {
        loop {
            let mut stream = tokio::select! {
                _ = &mut finished => break,
                stream = listener.accept() => stream?,
            };
            let wait = Duration::from_secs(4);
            let request: ControlRequest = read_message(&mut stream, wait).await?.unwrap();
            assert_eq!(
                request.expected_instance,
                Some(Incarnation::from_bytes([1; 16]))
            );
            let result = match request.method {
                ControlMethod::ToolsCall {
                    tool,
                    selection,
                    arguments,
                    ..
                } => {
                    assert!(matches!(selection, ToolSelection::Window { window_id, .. }
                        if window_id == Incarnation::from_bytes([2;16])));
                    assert_eq!(arguments["project_ids"], json!([PROJECT]));
                    assert_eq!(arguments["index_ids"], json!([INDEX]));
                    assert_eq!(arguments["member_availability"], "report");
                    if tool == "airk_search" {
                        assert_eq!(arguments["query"], "settlement");
                    } else {
                        assert_eq!(tool, "airk_status");
                    }
                    json!({"isError":false,"structuredContent":observation(*live.lock().unwrap())})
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
        let mut stdout = Vec::new();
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
        chat.line(&mut cx, "/search settlement".into(), |_| unreachable!())
            .unwrap();
        assert_eq!(chat.search.passages.len(), 1);
        assert!(chat.search.binding.is_some() && chat.search.cursor.is_some());
        assert_eq!(chat.search.query, "settlement");
        *head.lock().unwrap() = change;
        if matches!(change, Change::None) {
            chat.line(&mut cx, "/excerpt 1".into(), |_| unreachable!())
                .unwrap();
            chat.line(&mut cx, "/evidence add 1".into(), |_| unreachable!())
                .unwrap();
            let item = &chat.draft.evidence[0];
            assert_eq!(
                serde_json::to_value(&item.origin).unwrap(),
                observation(change)["ranking"][0]["origin"]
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
            assert!(String::from_utf8(stdout).unwrap().contains("ledger.lookup"));
        } else {
            let error = chat
                .line(&mut cx, command.into(), |_| unreachable!())
                .unwrap_err();
            assert_eq!(
                error.code,
                match change {
                    Change::Scope => "workbench_scope_changed",
                    Change::Publication => "workbench_publication_changed",
                    Change::None => unreachable!(),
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
}

#[tokio::test]
async fn single_index_search_reopens_and_attaches_the_returned_passage() -> anyhow::Result<()> {
    exercise(Change::None, "").await
}

#[tokio::test]
async fn changed_scope_disposes_of_every_cached_search_action() -> anyhow::Result<()> {
    for command in ["/excerpt 1", "/evidence add 1", "/more"] {
        exercise(Change::Scope, command).await?;
    }
    Ok(())
}

#[tokio::test]
async fn republishing_an_index_disposes_of_every_cached_search_action() -> anyhow::Result<()> {
    for command in ["/excerpt 1", "/evidence add 1", "/more"] {
        exercise(Change::Publication, command).await?;
    }
    Ok(())
}
