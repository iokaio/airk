// SPDX-License-Identifier: Apache-2.0
//! Cookieless browser bundle qualification over a real Windows loopback listener.
use super::*;
use crate::admin_plane::{AdminPlane, SelectedReadCaller, SelectionAuthority};
use airk_core::{
    agent_scope::CatalogListing,
    catalog_management::CatalogSource,
    index_catalog::{
        IndexDefinition, IndexId, Membership, PathScope, QueryProject, ScopeAtom, SourceImportState,
    },
    service::{ControlMethod, ControlResponse, ProjectRegistration},
    workbench_records::{
        Authority, RetentionMode,
        reads::{
            ReadWorkResult, SavedWorkBody, SavedWorkRecord, SavedWorkText, WorkDisclosureLevel,
            WorkPage, WorkReadRef, WorkStatus, WorkView,
        },
    },
};
use airk_endpoint::admin_contract::local::workbench::BrowserWorkbenchCall;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const PROJECT: &str = "prj_01010101010101010101010101010101";
const INDEX: &str = "idx_03030303030303030303030303030303";
const RECORD: &str = "04040404040404040404040404040404";
const PRIVATE: &str = "Decision text available after an explicit expansion";
const NAMESPACE: Incarnation = Incarnation::from_bytes([8; 16]);

fn listing(root: String, data: String) -> anyhow::Result<CatalogListing> {
    let project = PROJECT.parse()?;
    let index = INDEX.parse()?;
    let source = "src_05050505050505050505050505050505".parse()?;
    Ok(CatalogListing {
        namespace: NAMESPACE,
        revision: Some(CatalogRevision::INITIAL),
        indexes: vec![IndexDefinition {
            id: index,
            name: "Browser fixture index".into(),
            backing: ProjectRegistration::new(root.clone(), data, "fixture".into())?,
            definition_revision: CatalogRevision::INITIAL,
            source_revision: CatalogRevision::INITIAL,
            policy: None,
            tombstone: false,
            source_import: SourceImportState::Complete,
            description: None,
        }],
        projects: vec![QueryProject {
            id: project,
            name: "Browser qualification fixture".into(),
            definition_revision: CatalogRevision::INITIAL,
            scope_revision: CatalogRevision::INITIAL,
            defaults_revision: CatalogRevision::INITIAL,
            default_indexes: vec![index],
            description: None,
        }],
        memberships: vec![Membership {
            project_id: project,
            index_id: index,
            revision: CatalogRevision::INITIAL,
            scope: vec![ScopeAtom {
                source_root_id: source,
                kind: PathScope::Subtree,
                path: String::new(),
            }],
        }],
        sources: vec![CatalogSource {
            id: source,
            index_id: index,
            canonical_path: root,
            owner: true,
            enabled: true,
            aliases: vec![],
        }],
    })
}

#[derive(Default)]
struct Calls {
    titles: AtomicUsize,
    details: AtomicUsize,
    helper: AtomicUsize,
}

fn plane(listing: CatalogListing, calls: Arc<Calls>) -> AdminPlane {
    let helper = calls.clone();
    AdminPlane::new(
        Arc::new(|method| {
            Box::pin(async move {
                match method {
                    ControlMethod::Health => Ok(ControlResponse::Failure {
                        code: "fixture_health".into(),
                    }),
                    _ => anyhow::bail!("unexpected control operation"),
                }
            })
        }),
        Incarnation::from_bytes([5; 16]),
    )
    .with_browser_catalog(Arc::new(move || {
        let listing = listing.clone();
        Box::pin(async move { Ok(listing) })
    }))
    .with_scope_check(Arc::new(|request, _| {
        assert_eq!(request.namespace, NAMESPACE);
        assert_eq!(
            request.project_ids,
            vec![PROJECT.parse::<QueryProjectId>().unwrap()]
        );
        assert_eq!(request.index_ids, vec![INDEX.parse::<IndexId>().unwrap()]);
        Box::pin(async { Ok((Sha256Digest::from_bytes([6; 32]), CatalogRevision::INITIAL)) })
    }))
    .with_selection_authority(SelectionAuthority {
        register: Arc::new(|_| true),
        revoke: Arc::new(|_| {}),
    })
    .with_selection_reader(Arc::new(move |read| {
        assert_eq!(read.tool, "read_work");
        let reference: WorkReadRef = serde_json::from_value(read.arguments["ref"].clone()).unwrap();
        assert_eq!(reference.id.to_string(), RECORD);
        let full_text = match read.caller {
            SelectedReadCaller::Browser => {
                calls.titles.fetch_add(1, Ordering::SeqCst);
                None
            }
            SelectedReadCaller::BrowserDetail(expanded) => {
                assert_eq!(expanded, reference);
                calls.details.fetch_add(1, Ordering::SeqCst);
                Some(SavedWorkText {
                    saved_at_ms: 1,
                    retention: RetentionMode::UntilRemoved.stamp(1).unwrap(),
                    body: SavedWorkBody::Decision {
                        text: PRIVATE.into(),
                        authority: Authority::Unverified,
                        scope: "Isolated fixture".into(),
                    },
                })
            }
            SelectedReadCaller::BrowserIndexStatus => panic!("detail used the index-status route"),
            SelectedReadCaller::NativeOwner => panic!("browser entered the owner audience"),
        };
        Box::pin(async move {
            let result = ReadWorkResult::from_page(WorkPage {
                status: WorkStatus::Found,
                view: WorkView::Detail,
                reference,
                disclosure: if full_text.is_some() {
                    WorkDisclosureLevel::FullText
                } else {
                    WorkDisclosureLevel::TitlesOnly
                },
                record: Some(SavedWorkRecord {
                    title: "Browser fixture decision".into(),
                    decision_owner: Some("Fixture owner".into()),
                    citations: vec![],
                    locator: None,
                    full_text,
                }),
                references: vec![],
                next_cursor: None,
            });
            ControlResponse::ToolResult {
                result: airk_mcp::unified::success(serde_json::to_value(result).unwrap()),
            }
        })
    }))
    .with_browser_workbench(Arc::new(move |project, request| {
        assert_eq!(project.to_string(), PROJECT);
        use airk_endpoint::admin_contract::local::workbench::feedback::BrowserFeedbackRequest;
        let result = match request {
            BrowserWorkbenchCall::Capabilities => json!({"status":"capabilities","owner_generation":"11".repeat(16),"clients":[]}),
            BrowserWorkbenchCall::Feedback(BrowserFeedbackRequest::Form {}) => json!({"status":"form","owner_generation":"11".repeat(16),"report_types":[],"title_limit":120,"field_limit":4096}),
            _ => panic!("unexpected project helper request"),
        };
        helper.helper.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { Ok(result) })
    }))
}

async fn request(port: u16, path: &str, body: Option<Value>) -> anyhow::Result<String> {
    request_status(port, path, body, 200).await
}

async fn request_status(
    port: u16,
    path: &str,
    body: Option<Value>,
    status: u16,
) -> anyhow::Result<String> {
    let origin = format!("http://127.0.0.1:{port}");
    let host = format!("127.0.0.1:{port}");
    let mut client = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let wire = match body {
        Some(body) => {
            let body = body.to_string();
            format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nX-AIRK-Request: 1\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                crate::admin_plane::TEST_SECRET,
                body.len()
            )
        }
        None => format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\r\n",
            crate::admin_plane::TEST_SECRET
        ),
    };
    client.write_all(wire.as_bytes()).await?;
    let mut bytes = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), client.read_to_end(&mut bytes)).await??;
    let reply = String::from_utf8(bytes)?;
    anyhow::ensure!(reply.starts_with(&format!("HTTP/1.1 {status} ")), "{reply}");
    anyhow::ensure!(!reply.contains("set-cookie:"));
    Ok(reply)
}

#[tokio::test]
async fn browser_bundle_cookieless_record_and_helper_on_real_loopback() -> anyhow::Result<()> {
    let held = BoundEndpoint::bind(None)?;
    let port = held.port()?;
    let fixture = fixture(port)?;
    let gateway = fixture.gateway.clone();
    let source = airk_host::test_support::tempdir()?;
    let data = airk_host::test_support::tempdir()?;
    let listing = listing(
        source.path().display().to_string(),
        data.path().display().to_string(),
    )?;
    let calls = Arc::new(Calls::default());
    gateway.set_admin(Arc::new(plane(listing, calls.clone())));
    let shutdown = CancellationToken::new();
    let stop = shutdown.clone();
    let serve = tokio::spawn(async move { gateway.run(held, stop).await });
    let run = async {
        let shell = format!("/admin/spaces/{PROJECT}/workbench/records");
        let scoped = |op| format!("/admin/api/v1/spaces/{PROJECT}/call/{op}");
        if std::env::var_os("AIRK_TEST_BROWSER_INSPECT").is_some() {
            eprintln!("Browser fixture http://127.0.0.1:{port}{shell} index={INDEX} record={RECORD}");
            tokio::task::spawn_blocking(|| std::io::stdin().read_line(&mut String::new())).await??;
        } else {
            let page = request(port, &shell, None).await?;
            assert!(page.contains("/admin/assets/app."));
            let record = json!({"class":"decision","id":RECORD});
            let summary = request(port, &scoped("search.call"), Some(json!({
                "selection":{"namespace":NAMESPACE,"expected_catalog_revision":1,"index_ids":[INDEX],"project_ids":[PROJECT]},
                "method":{"tools_call":{"tool":"read_work","arguments":{"ref":record,"view":"detail"},
                          "selection":"admin","response_mode":"full","usage_client":"unknown"}}
            }))).await?;
            assert!(summary.contains("Browser fixture decision"), "{summary}");
            assert!(!summary.contains(PRIVATE));
            assert_eq!(calls.details.load(Ordering::SeqCst), 0);
            let detail = request(port, &scoped("workbench.record.details"), Some(json!({"index_id":INDEX,"ref":record}))).await?;
            assert!(detail.contains(PRIVATE), "{detail}");
            let helper = request(port, &scoped("workbench.capabilities"), Some(json!({}))).await?;
            assert!(helper.contains("owner_generation"), "{helper}");
            let feedback = scoped("workbench.feedback");
            let form = request(port, &feedback, Some(json!({"action":"form"}))).await?;
            assert!(form.contains("report_types"), "{form}");
            let forged = request_status(port, &feedback, Some(json!({"action":"form","confirmed":true})),400).await?;
            assert!(forged.contains("admin_malformed_request"), "{forged}");
        }
        assert_eq!(calls.titles.load(Ordering::SeqCst), 1);
        assert_eq!(calls.details.load(Ordering::SeqCst), 1);
        assert_eq!(calls.helper.load(Ordering::SeqCst), 2);
        Ok::<_, anyhow::Error>(())
    }.await;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(5), serve).await???;
    run
}
