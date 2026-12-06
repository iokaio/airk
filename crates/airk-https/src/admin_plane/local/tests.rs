// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::index_catalog::QueryProject;
use http_body_util::Full;
use std::sync::atomic::{AtomicUsize, Ordering};

const PROJECT: &str = "prj_01010101010101010101010101010101";
const OTHER: &str = "prj_02020202020202020202020202020202";
const INDEX: &str = "idx_03030303030303030303030303030303";
const RECORD: &str = "04040404040404040404040404040404";
const PORT: u16 = 9332;

fn fixture() -> CatalogListing {
    CatalogListing {
        namespace: Incarnation::from_bytes([8; 16]),
        revision: Some(CatalogRevision::INITIAL),
        indexes: vec![],
        projects: vec![QueryProject {
            id: PROJECT.parse().unwrap(),
            name: "Current project label".into(),
            definition_revision: CatalogRevision::INITIAL,
            scope_revision: CatalogRevision::INITIAL,
            defaults_revision: CatalogRevision::INITIAL,
            default_indexes: vec![],
            description: None,
        }],
        memberships: vec![],
        sources: vec![],
    }
}

fn plane() -> AdminPlane {
    AdminPlane::new(
        Arc::new(|_| Box::pin(async { panic!("unexpected original control dispatch") })),
        Incarnation::from_bytes([9; 16]),
    )
    .with_browser_catalog(Arc::new(|| Box::pin(async { Ok(fixture()) })))
}

fn post(path: String, origin: &str, body: Value) -> Request<Full<Bytes>> {
    Request::post(path)
        .header("host", "localhost:9332")
        .header("origin", origin)
        .header("content-type", "application/json")
        .header("x-airk-request", "1")
        .header(
            "authorization",
            format!("Bearer {}", super::super::TEST_SECRET),
        )
        .body(Full::new(Bytes::from(body.to_string())))
        .unwrap()
}

#[tokio::test]
async fn admin_client_inventory_retains_passive_installations_and_requires_local_admission() {
    const PATH: &str = "/admin/api/v1/call/workbench.client_inventory";
    const ORIGIN: &str = "http://localhost:9332";
    let plane = plane();
    let response = plane
        .client_inventory(b"{}", || {
            inventory::installed(|id| {
                (id == "grok" || id == "agy")
                    .then(|| std::path::PathBuf::from(format!("/fixture/{id}")))
            })
        })
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let body: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(
        body,
        json!({
            "schema": "airk-admin/1",
            "ok": true,
            "operation": "workbench.client_inventory",
            "result": { "clients": [
                {"adapter_id": "grok", "executable": "/fixture/grok"},
                {"adapter_id": "agy", "executable": "/fixture/agy"}
            ]}
        })
    );

    assert_eq!(
        plane
            .handle(
                post(PATH.into(), ORIGIN, json!({"start":true})),
                Some(ConnectionPeer::proven(PeerProof::SameUser)),
                PORT,
                false
            )
            .await
            .status(),
        400,
    );
    let response = plane
        .handle(
            post(PATH.into(), ORIGIN, json!({})),
            Some(ConnectionPeer::proven(PeerProof::SameUser)),
            PORT,
            false,
        )
        .await;
    assert_eq!(response.status(), 200);
    let observed: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(observed["operation"], "workbench.client_inventory");
    assert!(observed["result"]["clients"].is_array());

    let mut unsigned = post(PATH.into(), ORIGIN, json!({}));
    unsigned.headers_mut().remove(http::header::AUTHORIZATION);
    assert_eq!(
        plane
            .handle(
                unsigned,
                Some(ConnectionPeer::proven(PeerProof::SameUser)),
                PORT,
                false
            )
            .await
            .status(),
        401,
    );
    assert_eq!(
        plane
            .handle(
                post(PATH.into(), ORIGIN, json!({})),
                Some(ConnectionPeer::proven(PeerProof::Unavailable)),
                PORT,
                false
            )
            .await
            .status(),
        403,
    );
}

#[tokio::test]
async fn bearer_scoring_status_is_read_only_and_matches_native() {
    use airk_core::workbench_scoring::Request as ScoringRequest;
    use airk_endpoint::admin_contract::{Authorization, Effect};
    use hyper::header::{HOST, ORIGIN, SET_COOKIE};

    const PATH: &str = "/admin/api/v1/call/workbench.scoring_status";
    const SAME_ORIGIN: &str = "http://localhost:9332";
    let expected = json!({
        "status": "workbench_scoring",
        "scoring": {
            "schema": "airk.workbench.scoring-status/3",
            "configuration_revision": "fixture-revision",
            "search_enabled": true,
            "screen_context_enabled": false,
            "target": "x86_64-pc-windows-msvc",
            "model": "Alibaba-NLP/gte-reranker-modernbert-base",
            "model_revision": "f7481e6055501a30fb19d090657df9ec1f79ab2c",
            "catalog_sha256": "2525252525252525252525252525252525252525252525252525252525252525",
            "verification": "verified",
            "active_route": {"vendor":"other","backend":"cpu","availability":"verified"},
            "ordinary_retrieval": true
        }
    });
    let scoring: airk_core::workbench_scoring::Status =
        serde_json::from_value(expected["scoring"].clone()).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let plane = AdminPlane::new(
        Arc::new(move |method| {
            assert!(matches!(
                method,
                ControlMethod::WorkbenchScoring {
                    request: ScoringRequest::Status
                }
            ));
            observed.fetch_add(1, Ordering::SeqCst);
            let result = ControlResponse::WorkbenchScoring {
                scoring: scoring.clone(),
            };
            Box::pin(async move { Ok(result) })
        }),
        Incarnation::from_bytes([9; 16]),
    );
    let same_user = || Some(ConnectionPeer::proven(PeerProof::SameUser));
    let status_request = || post(PATH.into(), SAME_ORIGIN, json!({}));
    let response = plane
        .handle(status_request(), same_user(), PORT, false)
        .await;
    assert_eq!(response.status(), 200);
    assert!(!response.headers().contains_key(SET_COOKIE));
    let response: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(response["operation"], "workbench.scoring_status");
    assert_eq!(response["result"], expected);

    let table = operations::table().unwrap();
    let row = table.admin_row("workbench.scoring_status").unwrap();
    assert_eq!(row.effect, Effect::Read);
    assert!(row.authorization.contains(&Authorization::AdminLocalRead));
    assert!(row.request_key.is_none());

    let mut wrong_host = status_request();
    wrong_host
        .headers_mut()
        .insert(HOST, "localhost:9333".parse().unwrap());
    let mut missing_origin = status_request();
    missing_origin.headers_mut().remove(ORIGIN);
    let mut get = status_request();
    *get.method_mut() = hyper::Method::GET;
    for (request, peer, expected_status) in [
        (wrong_host, same_user(), 403),
        (missing_origin, same_user(), 403),
        (
            post(PATH.into(), "http://127.0.0.1:9332", json!({})),
            same_user(),
            403,
        ),
        (
            status_request(),
            Some(ConnectionPeer::proven(PeerProof::Unavailable)),
            403,
        ),
        (get, same_user(), 405),
    ] {
        let response = plane.handle(request, peer, PORT, false).await;
        assert_eq!(response.status(), expected_status);
    }

    let mut writes = vec![
        json!({"workbench.scoring.search": false}),
        json!({"workbench.scoring.screenContext": true}),
        json!({"phase": "prepare"}),
        json!([]),
    ];
    let contextual = json!({
        "workbench_scoring": {
            "request": {
                "operation": "score_screen_context",
                "query": "fixture",
                "ordinary_count": 0,
                "candidates": []
            }
        }
    });
    assert!(matches!(
        serde_json::from_value::<ControlMethod>(contextual.clone()).unwrap(),
        ControlMethod::WorkbenchScoring {
            request: ScoringRequest::ScoreScreenContext { .. }
        }
    ));
    assert!(table.never_over_http(&contextual));
    assert!(!operations::names("WorkbenchScoring.Status", &contextual));
    writes.push(contextual);
    for operation in ["provision", "import", "cancel", "recover", "remove"] {
        let body = json!({"workbench_scoring":{"request":{"operation":operation}}});
        assert!(serde_json::from_value::<ControlMethod>(body.clone()).is_err());
        assert!(!table.never_over_http(&body));
        assert!(!operations::names("WorkbenchScoring.Status", &body));
        writes.push(body);
    }
    for body in writes {
        let response = plane
            .handle(
                post(PATH.into(), SAME_ORIGIN, body),
                same_user(),
                PORT,
                false,
            )
            .await;
        assert_eq!(response.status(), 400);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn project_scope_describes_the_selected_bookmark_with_bearer() {
    let plane = plane();
    for (project, state) in [(PROJECT, "unindexed"), (OTHER, "not_found")] {
        let request = post(
            format!("/admin/api/v1/spaces/{project}/call/project.describe"),
            "http://localhost:9332",
            json!({}),
        );
        let response = plane
            .handle(
                request,
                Some(ConnectionPeer::proven(PeerProof::SameUser)),
                PORT,
                false,
            )
            .await;
        assert_eq!(response.status(), 200);
        let response: Value =
            serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(response["result"]["state"], state);
        assert_eq!(response["result"]["project_id"], project);
    }
}

#[test]
fn project_bookmark_keeps_its_identity_when_the_registered_root_moves() {
    use airk_core::{
        catalog_management::CatalogSource,
        index_catalog::{IndexDefinition, Membership, PathScope, ScopeAtom},
        service::ProjectRegistration,
    };
    let project: QueryProjectId = PROJECT.parse().unwrap();
    let index: IndexId = INDEX.parse().unwrap();
    let root = "src_05050505050505050505050505050505".parse().unwrap();
    let mut listing = fixture();
    let old = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("absent-project-source");
    let current = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let old = old.to_str().unwrap().to_owned();
    let current = current.to_str().unwrap().to_owned();
    listing.indexes.push(IndexDefinition {
        id: index,
        name: "Project index".into(),
        backing: ProjectRegistration::new(old.clone(), old.clone(), "fixture".into()).unwrap(),
        definition_revision: CatalogRevision::INITIAL,
        source_revision: CatalogRevision::INITIAL,
        policy: None,
        tombstone: false,
        source_import: SourceImportState::Complete,
        description: None,
    });
    listing.memberships.push(Membership {
        project_id: project,
        index_id: index,
        revision: CatalogRevision::INITIAL,
        scope: vec![ScopeAtom {
            source_root_id: root,
            kind: PathScope::Subtree,
            path: String::new(),
        }],
    });
    listing.sources.push(CatalogSource {
        id: root,
        index_id: index,
        canonical_path: old,
        owner: true,
        enabled: true,
        aliases: vec![],
    });
    let missing = describe(&listing, project);
    assert_eq!(missing["state"], "partial");
    assert_eq!(missing["members"][0]["roots"][0]["state"], "missing");
    listing.sources[0].canonical_path = current.clone();
    let moved = describe(&listing, project);
    assert_eq!(moved["project_id"], PROJECT);
    assert_eq!(moved["state"], "catalogued");
    assert_eq!(moved["members"][0]["roots"][0]["path"], current);
    listing.indexes[0].source_import = SourceImportState::PendingMetadata;
    assert_eq!(describe(&listing, project)["state"], "unindexed");
    assert_eq!(moved["members"][0]["roots"][0]["state"], "present");
}

#[tokio::test]
async fn project_evidence_cursor_cannot_recover_an_old_grant() {
    let admissions = Arc::new(AtomicUsize::new(0));
    let revoked = Arc::new(AtomicUsize::new(0));
    let plane = plane()
        .with_scope_check(Arc::new(|_, _| {
            Box::pin(async { Ok((Sha256Digest::from_bytes([6; 32]), CatalogRevision::INITIAL)) })
        }))
        .with_selection_authority(SelectionAuthority {
            register: Arc::new({
                let admissions = admissions.clone();
                move |_| admissions.fetch_add(1, Ordering::SeqCst) == 0
            }),
            revoke: Arc::new({
                let revoked = revoked.clone();
                move |nonces| {
                    revoked.fetch_add(nonces.len(), Ordering::SeqCst);
                }
            }),
        })
        .with_selection_reader(Arc::new(|read| {
            assert!(read.arguments.get("cursor").is_none());
            Box::pin(async {
                ControlResponse::ToolResult {
                    result: json!({"isError":false,"structuredContent":{"cursor":"issued evidence cursor"}}),
                }
            })
        }));
    let request = |arguments| {
        post(
            format!("/admin/api/v1/spaces/{PROJECT}/call/search.call"),
            "http://localhost:9332",
            json!({
                "selection":{"namespace":Incarnation::from_bytes([8;16]),
                    "expected_catalog_revision":1,"index_ids":[INDEX],"project_ids":[PROJECT]},
                "method":{"tools_call":{"tool":"list_files","selection":"admin",
                    "arguments":arguments,"response_mode":"full","usage_client":"unknown"}}
            }),
        )
    };
    let call = |args| {
        plane.handle(
            request(args),
            Some(ConnectionPeer::proven(PeerProof::SameUser)),
            PORT,
            false,
        )
    };
    let response = call(json!({})).await;
    assert_eq!(response.status(), 200);
    let body: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(
        body["result"]["result"]["structuredContent"]["cursor"],
        "issued evidence cursor"
    );
    assert_eq!(revoked.load(Ordering::SeqCst), 1);

    let response = call(json!({"cursor":"issued evidence cursor"})).await;
    let body: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(body["error"]["code"], "scoped_read_unavailable", "{body}");
    assert_eq!(admissions.load(Ordering::SeqCst), 2);
    assert_eq!(revoked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn project_search_derives_browser_caller_from_http_even_with_cli_usage_label() {
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let plane = plane()
        .with_scope_check(Arc::new(|_, _| {
            Box::pin(async { Ok((Sha256Digest::from_bytes([6; 32]), CatalogRevision::INITIAL)) })
        }))
        .with_selection_authority(SelectionAuthority {
            register: Arc::new(|_| true),
            revoke: Arc::new(|_| {}),
        })
        .with_selection_reader(Arc::new(move |read| {
            assert_eq!(read.caller, SelectedReadCaller::Browser);
            assert_eq!(read.client, airk_core::usage::ClientFamily::Cli);
            observed.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {
                ControlResponse::Failure {
                    code: "titles_selected".into(),
                }
            })
        }));
    let request = post(
        format!("/admin/api/v1/spaces/{PROJECT}/call/search.call"),
        "http://localhost:9332",
        json!({
            "selection":{
                "namespace":Incarnation::from_bytes([8;16]),
                "expected_catalog_revision":1,
                "index_ids":[INDEX],
                "project_ids":[PROJECT]
            },
            "method":{"tools_call":{
                "selection":"admin",
                "tool":"read_work",
                "arguments":{"ref":{"class":"decision","id":RECORD}},
                "response_mode":"full",
                "usage_client":"cli"
            }}
        }),
    );
    let response = plane
        .handle(
            request,
            Some(ConnectionPeer::proven(PeerProof::SameUser)),
            PORT,
            false,
        )
        .await;
    let body: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(body["error"]["code"], "titles_selected");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn scoped_web_policy_gate_refuses_before_dispatch_and_explains_owner_channel() {
    let plane = plane();
    for (operation, status, code) in [
        ("agents.settings_apply", 409, "settings_owner_required"),
        (
            "workbench.record.disclosure",
            409,
            "settings_owner_required",
        ),
        ("workbench.not_an_operation", 404, "admin_operation_unknown"),
    ] {
        let request = post(
            format!("/admin/api/v1/spaces/{PROJECT}/call/{operation}"),
            "http://localhost:9332",
            json!({"prepared":"01010101010101010101010101010101"}),
        );
        let response = plane
            .handle(
                request,
                Some(ConnectionPeer::workbench_fixture()),
                PORT,
                false,
            )
            .await;
        assert_eq!(response.status(), status);
        let envelope: Value =
            serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(envelope["error"]["code"], code);
        if status == 409 {
            assert_eq!(
                envelope["error"]["native"]["hint"],
                "Use the AIRK CLI or VS Code to change these settings."
            );
        }
    }
}

#[tokio::test]
async fn project_detail_requires_retained_peer_and_binds_non_owner_single_record() {
    let scopes = Arc::new(AtomicUsize::new(0));
    let registers = scopes.clone();
    let revokes = scopes.clone();
    let plane = plane()
        .with_scope_check(Arc::new(|selection, _| {
            assert_eq!(
                selection.project_ids,
                vec![PROJECT.parse::<QueryProjectId>().unwrap()]
            );
            assert_eq!(selection.index_ids, vec![INDEX.parse::<IndexId>().unwrap()]);
            Box::pin(async { Ok((Sha256Digest::from_bytes([6; 32]), CatalogRevision::INITIAL)) })
        }))
        .with_selection_authority(SelectionAuthority {
            register: Arc::new(move |_| {
                registers.fetch_add(1, Ordering::SeqCst);
                true
            }),
            revoke: Arc::new(move |ids| {
                assert_eq!(ids.len(), 1);
                revokes.fetch_sub(1, Ordering::SeqCst);
            }),
        })
        .with_selection_reader(Arc::new(|read| {
            let SelectedReadCaller::BrowserDetail(reference) = read.caller else {
                panic!("detail did not carry a browser-only single-record audience")
            };
            assert_eq!(reference.id.to_string(), RECORD);
            assert_eq!(read.tool, "read_work");
            assert_eq!(read.arguments["view"], "detail");
            assert!(read.arguments["cursor"].is_null());
            use airk_core::workbench_records::reads::{
                WorkDisclosureLevel, WorkPage, WorkStatus, WorkView,
            };
            Box::pin(async move {
                let result = ReadWorkResult::from_page(WorkPage {
                    status: WorkStatus::NotFound,
                    view: WorkView::Detail,
                    reference,
                    disclosure: WorkDisclosureLevel::FullText,
                    record: None,
                    references: vec![],
                    next_cursor: None,
                });
                ControlResponse::ToolResult {
                    result: airk_mcp::unified::success(serde_json::to_value(result).unwrap()),
                }
            })
        }));
    let request = |origin| {
        post(
            format!("/admin/api/v1/spaces/{PROJECT}/call/workbench.record.details"),
            origin,
            json!({"index_id":INDEX,"ref":{"class":"decision","id":RECORD}}),
        )
    };
    let foreign = plane
        .handle(
            request("http://127.0.0.1:9332"),
            Some(ConnectionPeer::workbench_fixture()),
            PORT,
            false,
        )
        .await;
    assert_eq!(foreign.status(), 403);
    let missing = plane
        .handle(
            request("http://localhost:9332"),
            Some(ConnectionPeer::proven(PeerProof::SameUser)),
            PORT,
            false,
        )
        .await;
    assert_eq!(missing.status(), 403);
    assert_eq!(scopes.load(Ordering::SeqCst), 0);
    let response = plane
        .handle(
            request("http://localhost:9332"),
            Some(ConnectionPeer::workbench_fixture()),
            PORT,
            false,
        )
        .await;
    assert_eq!(scopes.load(Ordering::SeqCst), 1);
    let outcome: Value =
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(outcome["result"]["schema"], "airk.workbench.read-work/1");
    assert_eq!(outcome["result"]["result"]["ref"]["id"], RECORD);
    assert_eq!(outcome["result"]["result"]["status"], "not_found");
    assert!(outcome["result"].get("structuredContent").is_none());
    assert_eq!(scopes.load(Ordering::SeqCst), 0);
}

const INDEX_STATUS_PATH: &str = "/admin/api/v1/call/indexes.status";
const LOCAL_ORIGIN: &str = "http://localhost:9332";

/// A plane whose selected read answers `status` and counts live selections.
fn index_status_plane(
    status: Value,
    scope: Result<(), &'static str>,
    reads: Arc<AtomicUsize>,
    held: Arc<AtomicUsize>,
) -> AdminPlane {
    let registers = held.clone();
    plane()
        .with_scope_check(Arc::new(move |selection, _| {
            assert_eq!(selection.namespace, Incarnation::from_bytes([8; 16]));
            assert_eq!(
                selection.expected_catalog_revision,
                CatalogRevision::INITIAL
            );
            assert_eq!(selection.index_ids, vec![INDEX.parse::<IndexId>().unwrap()]);
            assert!(selection.project_ids.is_empty());
            Box::pin(async move {
                scope
                    .map(|()| (Sha256Digest::from_bytes([6; 32]), CatalogRevision::INITIAL))
                    .map_err(str::to_owned)
            })
        }))
        .with_selection_authority(SelectionAuthority {
            register: Arc::new(move |_| {
                registers.fetch_add(1, Ordering::SeqCst);
                true
            }),
            revoke: Arc::new(move |ids| {
                assert_eq!(ids.len(), 1);
                held.fetch_sub(1, Ordering::SeqCst);
            }),
        })
        .with_selection_reader(Arc::new(move |read| {
            assert_eq!(read.caller, SelectedReadCaller::BrowserIndexStatus);
            assert_eq!(read.tool, "airk_status");
            assert!(read.arguments.is_empty());
            assert_eq!(read.mode, airk_core::service::ToolResponseMode::Full);
            assert_eq!(read.selection.index_ids.len(), 1);
            assert!(read.read_attempt.is_none());
            reads.fetch_add(1, Ordering::SeqCst);
            let result = airk_mcp::unified::success(status.clone());
            Box::pin(async move { ControlResponse::ToolResult { result } })
        }))
}

async fn index_status_reply(plane: &AdminPlane, body: Value) -> (u16, Value) {
    let response = plane
        .handle(
            post(INDEX_STATUS_PATH.into(), LOCAL_ORIGIN, body),
            Some(ConnectionPeer::proven(PeerProof::SameUser)),
            PORT,
            false,
        )
        .await;
    let status = response.status().as_u16();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn index_status_runs_the_status_tool_over_one_index_and_releases_its_selection() {
    use airk_endpoint::admin_contract::{Authorization, Effect, Surface};

    let reads = Arc::new(AtomicUsize::new(0));
    let held = Arc::new(AtomicUsize::new(0));
    let ready = json!({
        "version": "1.9.0",
        "health": "ok",
        "index_state": "available",
        "publication": {"token": "fixture-publication"},
        "files": 1441,
        "chunks": 20250,
        "indexed_vectors": 20250,
        "semantic_readiness": {"state": "ready", "completed_artifacts": 1441, "selected_artifacts": 1441},
        "freshness": {"state": "idle", "live_source_verified": false}
    });
    let plane = index_status_plane(ready.clone(), Ok(()), reads.clone(), held.clone());
    let (status, reply) = index_status_reply(&plane, json!({"index_id": INDEX})).await;
    assert_eq!(status, 200);
    assert_eq!(reply["schema"], "airk-admin/1");
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["operation"], "indexes.status");
    assert_eq!(reply["result"]["status"], "tool_result");
    assert_eq!(reply["result"]["result"]["isError"], false);
    // Every field of the native status reaches the browser unchanged.
    assert_eq!(reply["result"]["result"]["structuredContent"], ready);
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    assert_eq!(
        held.load(Ordering::SeqCst),
        0,
        "the selection outlived its reply"
    );

    let table = operations::table().unwrap();
    let row = table.admin_row("indexes.status").unwrap();
    assert_eq!(row.method, "IndexStatus");
    assert_eq!(row.effect, Effect::Read);
    assert_eq!(row.surfaces, vec![Surface::Admin]);
    assert_eq!(row.authorization, vec![Authorization::AdminLocalRead]);
    assert!(row.request_key.is_none() && row.confirmation.is_none());
}

#[tokio::test]
async fn index_status_delivers_the_service_starting_status_without_counts() {
    let reads = Arc::new(AtomicUsize::new(0));
    let held = Arc::new(AtomicUsize::new(0));
    // Decision 84: a typed success that observes no index.
    let starting = json!({
        "version": "1.9.0",
        "health": "unknown",
        "index_state": "unknown",
        "publication": null,
        "files": null,
        "chunks": null,
        "requested_scope": {"confirmed": false, "selection": {"index_ids": [INDEX]}},
        "index_error": {
            "code": "service_starting",
            "stage": "observation",
            "retryable": true,
            "message": "The AIRK service is starting, so index readiness is not observed yet. Check status again shortly.",
            "warm_up": {"uptime_ms": 41000, "startup_window_ms": 300000}
        }
    });
    let plane = index_status_plane(starting.clone(), Ok(()), reads.clone(), held.clone());
    let (status, reply) = index_status_reply(&plane, json!({"index_id": INDEX})).await;
    assert_eq!(status, 200);
    assert_eq!(reply["ok"], true);
    let body = &reply["result"]["result"]["structuredContent"];
    assert_eq!(*body, starting);
    assert!(body["files"].is_null() && body["chunks"].is_null());
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    assert_eq!(held.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn index_status_refuses_an_unadmitted_index_and_malformed_requests_before_reading() {
    let reads = Arc::new(AtomicUsize::new(0));
    let held = Arc::new(AtomicUsize::new(0));
    let plane = index_status_plane(
        json!({"index_state": "available", "files": 7}),
        Err("scoped_read_unavailable"),
        reads.clone(),
        held.clone(),
    );
    let (status, reply) = index_status_reply(&plane, json!({"index_id": INDEX})).await;
    assert_eq!(reply["ok"], false, "{status} {reply}");
    assert_eq!(reply["error"]["code"], "scoped_read_unavailable");
    assert!(reply.get("result").is_none());

    for body in [
        json!({}),
        json!({"index_id": "munarium"}),
        json!({"index_id": PROJECT}),
        json!({"index_id": INDEX, "tool": "airk_search"}),
        json!({"index_id": INDEX, "selection": {"index_ids": [INDEX]}}),
        json!([INDEX]),
        json!({"tools_call": {"tool": "airk_status", "arguments": {}, "selection": "admin"}}),
    ] {
        let (status, reply) = index_status_reply(&plane, body.clone()).await;
        assert_eq!(status, 400, "{body}");
        assert_eq!(reply["error"]["code"], "admin_malformed_request", "{body}");
    }

    let mut unsigned = post(
        INDEX_STATUS_PATH.into(),
        LOCAL_ORIGIN,
        json!({"index_id": INDEX}),
    );
    unsigned.headers_mut().remove(http::header::AUTHORIZATION);
    let same_user = || Some(ConnectionPeer::proven(PeerProof::SameUser));
    assert_eq!(
        plane
            .handle(unsigned, same_user(), PORT, false)
            .await
            .status(),
        401
    );
    for (request, peer) in [
        (
            post(
                INDEX_STATUS_PATH.into(),
                "http://127.0.0.1:9332",
                json!({"index_id": INDEX}),
            ),
            same_user(),
        ),
        (
            post(
                INDEX_STATUS_PATH.into(),
                LOCAL_ORIGIN,
                json!({"index_id": INDEX}),
            ),
            Some(ConnectionPeer::proven(PeerProof::Unavailable)),
        ),
    ] {
        assert_eq!(plane.handle(request, peer, PORT, false).await.status(), 403);
    }
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    assert_eq!(held.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn index_status_without_a_catalog_revision_is_a_scope_refusal() {
    let plane = AdminPlane::new(
        Arc::new(|_| Box::pin(async { panic!("unexpected original control dispatch") })),
        Incarnation::from_bytes([9; 16]),
    )
    .with_browser_catalog(Arc::new(|| {
        Box::pin(async {
            Ok(CatalogListing {
                revision: None,
                ..fixture()
            })
        })
    }));
    let (_, reply) = index_status_reply(&plane, json!({"index_id": INDEX})).await;
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "scoped_read_unavailable");

    let busy = AdminPlane::new(
        Arc::new(|_| Box::pin(async { panic!("unexpected original control dispatch") })),
        Incarnation::from_bytes([9; 16]),
    )
    .with_browser_catalog(Arc::new(|| Box::pin(async { Err("registry_busy") })));
    let (_, reply) = index_status_reply(&busy, json!({"index_id": INDEX})).await;
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "registry_busy");
    assert_eq!(reply["error"]["retryable"], true);
}
