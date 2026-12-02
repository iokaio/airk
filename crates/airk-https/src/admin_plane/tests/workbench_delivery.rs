// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{
    index_catalog::IndexId,
    service_events::{
        workbench::{
            WorkbenchEventPage, WorkbenchEventPosition, WorkbenchEventScope,
            WorkbenchEventSnapshot, WorkbenchNativeEvent, WorkbenchTrailNotice,
            WorkbenchTrailObservationKind, WorkbenchTrailReadRequest, WorkbenchTrailStatus,
        },
        workbench_lifecycle::{WorkbenchOwnerEvent, WorkbenchTurnCursor},
    },
    workbench_records::WorkbenchId,
};
use contract::workbench_events::{
    WORKBENCH_PAGE_BOOTSTRAP_PATH, WORKBENCH_PAGE_HEADER, WORKBENCH_PAGE_RENEW_PATH,
    WorkbenchStreamResync,
};
use std::{
    sync::atomic::{AtomicBool, AtomicUsize},
    time::Instant,
};
use tokio::sync::Notify;

const OWNER: Incarnation = Incarnation::from_bytes([1; 16]);
const CONVERSATION: Incarnation = Incarnation::from_bytes([2; 16]);
const CLICK: Incarnation = Incarnation::from_bytes([3; 16]);
const OTHER_CLICK: Incarnation = Incarnation::from_bytes([4; 16]);

fn turn_scope() -> WorkbenchEventScope {
    WorkbenchEventScope::Turn {
        conversation_id: CONVERSATION,
        click_id: CLICK,
    }
}

fn turn_snapshot() -> WorkbenchEventSnapshot {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/split/i3/workbench_event_cases.json"
    ))
    .unwrap();
    let retained = cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "retained_gap_remains_visible_after_current_checkpoint")
        .unwrap();
    serde_json::from_value(retained["expected"]["current_lines"][0]["snapshot"].clone()).unwrap()
}

#[test]
fn workbench_trail_notice_suppresses_an_unadmitted_root() {
    use airk_core::{
        index_catalog::{PathScope, ScopeAtom},
        workbench_records::TrailEvent,
    };
    let row: TrailEvent = serde_json::from_str(
        include_str!("../../../../airk-core/tests/fixtures/workbench_records/trail-event-v1.jsonl")
            .lines()
            .nth(3)
            .unwrap(),
    )
    .unwrap();
    let locator = row.event.locator().unwrap();
    let below = ScopeAtom {
        source_root_id: locator.source_root_id,
        kind: PathScope::Subtree,
        path: "tests".into(),
    };
    let outside = ScopeAtom {
        path: "tests-other".into(),
        ..below.clone()
    };
    let project = |roots: &[ScopeAtom]| {
        WorkbenchTrailNotice::from_admitted_row(&row, row.index_id, row.session_id, roots)
    };
    assert!(project(&[outside]).is_none());
    let notice = serde_json::to_value(project(&[below]).unwrap()).unwrap();
    assert_eq!(notice["sequence"], 4);
    assert_eq!(notice["observation_kind"], "output_assertion");
    assert!(notice.get("source_relative_path").is_none());
    assert!(notice.get("event").is_none());
}

fn trail_notice() -> WorkbenchTrailNotice {
    serde_json::from_value(json!({
        "event_id":"04".repeat(16),"index_id":format!("idx_{}", "05".repeat(16)),
        "session_id":"02".repeat(16),"turn_id":null,"sequence":91,
        "status":"asserted","observation_kind":"agent_statement"
    }))
    .unwrap()
}

#[derive(Clone)]
struct TestOwner {
    alive: Arc<AtomicBool>,
    lease: Arc<WorkbenchPageLease>,
}

struct Fixture {
    launches: AtomicUsize,
    peer_checks: AtomicUsize,
    reads: AtomicUsize,
    observed: Notify,
    count: u32,
    text_bytes: AtomicUsize,
    service: Incarnation,
    clock: Arc<AtomicU64>,
    draws: Arc<AtomicU64>,
    owners: Mutex<Vec<TestOwner>>,
}

impl Fixture {
    fn owner(&self, index: usize) -> TestOwner {
        self.owners.lock().unwrap()[index].clone()
    }
}

struct Source {
    fixture: Arc<Fixture>,
    owner: TestOwner,
}

impl WorkbenchPageSource for Source {
    fn owner_id(&self) -> Incarnation {
        OWNER
    }
    fn is_live(&self) -> bool {
        self.owner.alive.load(Ordering::SeqCst)
    }
    fn admits_peer(&self, peer: WorkbenchPeer) -> bool {
        self.fixture.peer_checks.fetch_add(1, Ordering::SeqCst);
        peer.client.ip().is_loopback()
    }
    fn scope_live(&self, scope: &WorkbenchEventScope, grant: Option<SelectionScopeRef>) -> bool {
        match scope {
            WorkbenchEventScope::Turn {
                conversation_id,
                click_id,
            } => *conversation_id == CONVERSATION && matches!(*click_id, CLICK | OTHER_CLICK),
            WorkbenchEventScope::Trail { .. } => grant.is_some_and(|grant| {
                grant.owner == SelectionOwnerKind::Admin
                    && grant.service_instance == self.fixture.service
            }),
        }
    }

    fn read(
        &self,
        query: WorkbenchRead,
    ) -> Pin<Box<dyn Future<Output = Result<WorkbenchEventPage, WorkbenchStreamResync>> + Send>>
    {
        let after = query.position.as_ref().map_or(0, |position| position.after);
        let position = |generation, after| WorkbenchEventPosition {
            source_generation: generation,
            scope: query.scope.clone(),
            after,
            through: None,
        };
        let page = match query.scope {
            WorkbenchEventScope::Turn { .. } if query.current => WorkbenchEventPage {
                events: Vec::new(),
                snapshot: Some(turn_snapshot()),
                next: None,
                tail: position(OWNER, u64::from(self.fixture.count)),
                gap: false,
            },
            WorkbenchEventScope::Turn { click_id, .. } => {
                let text_bytes = self.fixture.text_bytes.load(Ordering::SeqCst);
                let tail = u64::from(self.fixture.count);
                let through = query.position.and_then(|p| p.through).unwrap_or(tail);
                let last = (after + 32).min(through);
                let events = (after + 1..=last)
                    .map(|sequence| WorkbenchNativeEvent::Owner {
                        event: Box::new(WorkbenchOwnerEvent::Output {
                            cursor: WorkbenchTurnCursor {
                                owner_id: OWNER,
                                conversation_id: CONVERSATION,
                                click_id,
                                sequence: u32::try_from(sequence).unwrap(),
                            },
                            text: if text_bytes == 0 {
                                format!("event {sequence}")
                            } else {
                                "x".repeat(text_bytes)
                            },
                        }),
                    })
                    .collect();
                WorkbenchEventPage {
                    events,
                    snapshot: None,
                    next: (last < through).then(|| WorkbenchEventPosition {
                        through: Some(through),
                        ..position(OWNER, last)
                    }),
                    tail: position(OWNER, tail),
                    gap: false,
                }
            }
            WorkbenchEventScope::Trail { .. } => {
                let notice = trail_notice();
                WorkbenchEventPage {
                    events: (after < notice.sequence)
                        .then_some(WorkbenchNativeEvent::Trail { notice })
                        .into_iter()
                        .collect(),
                    snapshot: None,
                    next: None,
                    tail: position(self.fixture.service, 91),
                    gap: false,
                }
            }
        };
        self.fixture.reads.fetch_add(1, Ordering::SeqCst);
        self.fixture.observed.notify_one();
        Box::pin(async move { Ok(page) })
    }
}

fn workbench_plane(count: u32) -> (AdminPlane, Arc<Fixture>) {
    let (mut plane, _, clock) = r04_recovery_plane(vec![]);
    // This stream can issue more than 255 synthetic tokens in one session.
    let draws = Arc::new(AtomicU64::new(0));
    let counter = draws.clone();
    plane.random = Arc::new(move || {
        let mut bytes = [0; 32];
        bytes[..16].copy_from_slice(test_token(counter.fetch_add(1, Ordering::SeqCst)).as_bytes());
        Some(bytes)
    });
    let fixture = Arc::new(Fixture {
        launches: AtomicUsize::new(0),
        peer_checks: AtomicUsize::new(0),
        reads: AtomicUsize::new(0),
        observed: Notify::new(),
        count,
        text_bytes: AtomicUsize::new(0),
        service: plane.instance,
        clock,
        draws,
        owners: Mutex::new(Vec::new()),
    });
    let native = fixture.clone();
    (
        plane.with_workbench_launcher(Arc::new(move |_, lease| {
            native.launches.fetch_add(1, Ordering::SeqCst);
            let owner = TestOwner {
                alive: Arc::new(AtomicBool::new(true)),
                lease,
            };
            native.owners.lock().unwrap().push(owner.clone());
            Ok(Arc::new(Source {
                fixture: native.clone(),
                owner,
            }))
        })),
        fixture,
    )
}

fn test_token(draw: u64) -> Incarnation {
    let mut bytes = [0; 16];
    bytes[..8].copy_from_slice(&draw.to_le_bytes());
    Incarnation::from_bytes(bytes)
}

async fn post(
    plane: &AdminPlane,
    cookie: &str,
    csrf: &str,
    path: &str,
    credential: Option<&str>,
    body: Value,
) -> HttpResponse {
    post_from(
        plane,
        cookie,
        csrf,
        path,
        credential,
        body,
        ConnectionPeer::workbench_fixture(),
    )
    .await
}

async fn post_from(
    plane: &AdminPlane,
    cookie: &str,
    csrf: &str,
    path: &str,
    credential: Option<&str>,
    body: Value,
    peer: ConnectionPeer,
) -> HttpResponse {
    let mut request = api_call(cookie, csrf, "events", &body.to_string());
    *request.uri_mut() = path.parse().unwrap();
    if let Some(secret) = credential {
        request
            .headers_mut()
            .insert(WORKBENCH_PAGE_HEADER, secret.parse().unwrap());
    }
    plane.handle(request, Some(peer), PORT, false).await
}

async fn json_body(response: HttpResponse) -> Value {
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

async fn line(response: &mut HttpResponse) -> Value {
    let next = tokio::time::timeout(Duration::from_secs(5), response.body_mut().frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    serde_json::from_slice(&next.into_data().unwrap()).unwrap()
}

async fn page(plane: &AdminPlane) -> (String, String, String) {
    let (cookie, csrf) = sign_in(plane).await;
    let credential = bind_page(plane, &cookie, &csrf).await;
    (cookie, csrf, credential)
}

async fn bind_page(plane: &AdminPlane, cookie: &str, csrf: &str) -> String {
    let prepared = post(
        plane,
        cookie,
        csrf,
        WORKBENCH_PAGE_BOOTSTRAP_PATH,
        None,
        json!({"kind":"prepare"}),
    )
    .await;
    assert_eq!(prepared.status(), 200);
    let result = json_body(prepared).await;
    let bootstrap = &result["result"]["bootstrap"];
    let bind = || json!({"kind":"bind","bootstrap":bootstrap});
    let bound = post(
        plane,
        cookie,
        csrf,
        WORKBENCH_PAGE_BOOTSTRAP_PATH,
        None,
        bind(),
    )
    .await;
    assert_eq!(bound.status(), 200);
    let result = json_body(bound).await;
    let credential = result["result"]["page_credential"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(bootstrap, &credential);
    let replay = post(
        plane,
        cookie,
        csrf,
        WORKBENCH_PAGE_BOOTSTRAP_PATH,
        None,
        bind(),
    )
    .await;
    assert_eq!(replay.status(), 401);
    credential
}

async fn wait_reads(fixture: &Fixture, count: usize) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while fixture.reads.load(Ordering::SeqCst) < count {
            fixture.observed.notified().await;
        }
    })
    .await
    .unwrap();
}

async fn assert_missing_process_proof(response: HttpResponse) {
    assert_eq!(response.status(), 403);
    assert_eq!(
        json_body(response).await["error"]["code"],
        "admin_peer_refused"
    );
}

#[tokio::test]
async fn workbench_prepare_refuses_missing_process_proof_before_launch() {
    let (plane, fixture) = workbench_plane(2);
    let (cookie, csrf) = sign_in(&plane).await;
    let draws = fixture.draws.load(Ordering::SeqCst);
    let response = post_from(
        &plane,
        &cookie,
        &csrf,
        WORKBENCH_PAGE_BOOTSTRAP_PATH,
        None,
        json!({"kind":"prepare"}),
        ConnectionPeer::proven(PeerProof::SameUser),
    )
    .await;
    assert_missing_process_proof(response).await;
    assert_eq!(fixture.launches.load(Ordering::SeqCst), 0);
    assert_eq!(fixture.draws.load(Ordering::SeqCst), draws);
}

#[tokio::test]
async fn workbench_bind_renew_and_events_refuse_missing_process_proof() {
    let (plane, fixture) = workbench_plane(2);
    let (cookie, csrf) = sign_in(&plane).await;
    let prepared = post(
        &plane,
        &cookie,
        &csrf,
        WORKBENCH_PAGE_BOOTSTRAP_PATH,
        None,
        json!({"kind":"prepare"}),
    )
    .await;
    assert_eq!(prepared.status(), 200);
    let bootstrap = json_body(prepared).await["result"]["bootstrap"].clone();
    let bind = json!({"kind":"bind","bootstrap":bootstrap});
    let unproven = || ConnectionPeer::proven(PeerProof::SameUser);
    let peer_checks = fixture.peer_checks.load(Ordering::SeqCst);
    let refused = post_from(
        &plane,
        &cookie,
        &csrf,
        WORKBENCH_PAGE_BOOTSTRAP_PATH,
        None,
        bind.clone(),
        unproven(),
    )
    .await;
    assert_missing_process_proof(refused).await;
    assert_eq!(fixture.peer_checks.load(Ordering::SeqCst), peer_checks);

    let bound = post(
        &plane,
        &cookie,
        &csrf,
        WORKBENCH_PAGE_BOOTSTRAP_PATH,
        None,
        bind,
    )
    .await;
    assert_eq!(bound.status(), 200);
    let body = json_body(bound).await;
    let credential = body["result"]["page_credential"].as_str().unwrap();
    let peer_checks = fixture.peer_checks.load(Ordering::SeqCst);
    let lease = fixture.owner(0).lease;
    let deadline = lease.test_deadline();
    for (path, body) in [
        (
            WORKBENCH_PAGE_RENEW_PATH,
            json!({"schema":"airk.workbench.page-renew/1"}),
        ),
        (
            "/admin/api/v1/events",
            json!({"workbench":{"scope":turn_scope()}}),
        ),
    ] {
        let refused = post_from(
            &plane,
            &cookie,
            &csrf,
            path,
            Some(credential),
            body,
            unproven(),
        )
        .await;
        assert_missing_process_proof(refused).await;
    }
    assert_eq!(fixture.launches.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.peer_checks.load(Ordering::SeqCst), peer_checks);
    assert_eq!(fixture.reads.load(Ordering::SeqCst), 0);
    assert_eq!(lease.test_deadline(), deadline);
}

#[tokio::test]
async fn workbench_slow_reader_reconnects_without_resending_work() {
    let (plane, fixture) = workbench_plane(2);
    let (cookie, csrf, credential) = page(&plane).await;
    let mut body = post(
        &plane,
        &cookie,
        &csrf,
        "/admin/api/v1/events",
        Some(&credential),
        json!({"workbench":{"scope":turn_scope()}}),
    )
    .await;
    assert_eq!(body.status(), 200);
    wait_reads(&fixture, 1).await;
    let first = line(&mut body).await;
    assert_eq!(first["event"]["event"]["text"], "event 1");
    drop(body);
    let mut resumed = post(
        &plane,
        &cookie,
        &csrf,
        "/admin/api/v1/events",
        Some(&credential),
        json!({"workbench":{"scope":turn_scope(),"cursor":first["cursor"]}}),
    )
    .await;
    assert_eq!(
        line(&mut resumed).await["event"]["event"]["text"],
        "event 2"
    );
    assert_eq!(fixture.launches.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn workbench_overflow_ends_with_the_complete_queued_prefix() {
    let (plane, fixture) = workbench_plane(300);
    let (cookie, csrf, credential) = page(&plane).await;
    let mut body = post(
        &plane,
        &cookie,
        &csrf,
        "/admin/api/v1/events",
        Some(&credential),
        json!({"workbench":{"scope":turn_scope()}}),
    )
    .await;
    wait_reads(&fixture, 9).await;
    for sequence in 1..=256 {
        assert_eq!(
            line(&mut body).await["event"]["event"]["cursor"]["sequence"],
            sequence
        );
    }
    assert_eq!(
        line(&mut body).await,
        json!({"kind":"resync","reason":"overflow"})
    );
    assert_eq!(line(&mut body).await, json!({"kind":"closing"}));
}

#[tokio::test]
async fn workbench_logout_and_service_replacement_discard_private_backlog() {
    for reason in ["session_ended", "service_restarted"] {
        let (plane, fixture) = workbench_plane(2);
        let (cookie, csrf, credential) = page(&plane).await;
        let mut body = post(
            &plane,
            &cookie,
            &csrf,
            "/admin/api/v1/events",
            Some(&credential),
            json!({"workbench":{"scope":turn_scope()}}),
        )
        .await;
        wait_reads(&fixture, 1).await;
        if reason == "session_ended" {
            assert_eq!(
                post(
                    &plane,
                    &cookie,
                    &csrf,
                    "/admin/api/v1/session/logout",
                    None,
                    json!({})
                )
                .await
                .status(),
                200
            );
        } else {
            plane.end();
        }
        assert_eq!(
            line(&mut body).await,
            json!({"kind":"resync","reason":reason})
        );
        assert_eq!(line(&mut body).await, json!({"kind":"closing"}));
        assert_eq!(
            post(
                &plane,
                &cookie,
                &csrf,
                "/admin/api/v1/events",
                Some(&credential),
                json!({"workbench":{"scope":turn_scope()}})
            )
            .await
            .status(),
            401
        );
    }
}

#[tokio::test]
async fn workbench_renewal_uses_only_the_bound_page_and_i3_shape() {
    let (plane, _) = workbench_plane(2);
    let (cookie, csrf, credential) = page(&plane).await;
    let schema = json!({"schema":"airk.workbench.page-renew/1"});
    let refused = post(
        &plane,
        &cookie,
        &csrf,
        WORKBENCH_PAGE_RENEW_PATH,
        Some("wrong"),
        schema.clone(),
    )
    .await;
    assert_eq!(refused.status(), 401);
    let malformed = post(
        &plane,
        &cookie,
        &csrf,
        WORKBENCH_PAGE_RENEW_PATH,
        Some(&credential),
        json!({"id":OWNER,"request":{"renew_owner":{}}}),
    )
    .await;
    assert_eq!(malformed.status(), 400);
    let renewed = post(
        &plane,
        &cookie,
        &csrf,
        WORKBENCH_PAGE_RENEW_PATH,
        Some(&credential),
        schema,
    )
    .await;
    assert_eq!(renewed.status(), 200);
    assert_eq!(
        json_body(renewed).await["result"],
        json!({"schema":"airk.workbench.page-renew/1","owner_id":OWNER,"lease_ms":30000})
    );
}

async fn assert_stream_end(mut response: HttpResponse, reason: &str) {
    assert_eq!(response.status(), 200);
    assert_eq!(
        line(&mut response).await,
        json!({"kind":"resync","reason":reason})
    );
    assert_eq!(line(&mut response).await, json!({"kind":"closing"}));
    assert!(response.body_mut().frame().await.is_none());
}

async fn events(
    plane: &AdminPlane,
    cookie: &str,
    csrf: &str,
    credential: &str,
    subscription: Value,
) -> HttpResponse {
    post(
        plane,
        cookie,
        csrf,
        "/admin/api/v1/events",
        Some(credential),
        json!({"workbench": subscription}),
    )
    .await
}

#[tokio::test]
async fn workbench_revocation_overrides_an_overflowed_private_backlog() {
    let (plane, fixture) = workbench_plane(300);
    let (cookie, csrf, credential) = page(&plane).await;
    let response = events(
        &plane,
        &cookie,
        &csrf,
        &credential,
        json!({"scope":turn_scope()}),
    )
    .await;
    wait_reads(&fixture, 9).await;
    plane.end();
    assert_stream_end(response, "service_restarted").await;
}

#[tokio::test]
async fn workbench_byte_overflow_does_not_register_the_rejected_cursor() {
    let (plane, fixture) = workbench_plane(3);
    let text_bytes = 400 * 1024;
    fixture.text_bytes.store(text_bytes, Ordering::SeqCst);
    let (cookie, csrf, credential) = page(&plane).await;
    let first_draw = fixture.draws.load(Ordering::SeqCst);
    let mut response = events(
        &plane,
        &cookie,
        &csrf,
        &credential,
        json!({"scope":turn_scope()}),
    )
    .await;
    wait_reads(&fixture, 1).await;
    for sequence in 1..=2 {
        let delivered = line(&mut response).await;
        assert_eq!(delivered["event"]["event"]["cursor"]["sequence"], sequence);
        assert_eq!(
            delivered["event"]["event"]["text"].as_str().unwrap().len(),
            text_bytes
        );
    }
    assert_stream_end(response, "overflow").await;
    assert_eq!(fixture.draws.load(Ordering::SeqCst), first_draw + 3);
    let rejected = test_token(first_draw + 2);
    assert!(
        plane
            .secrets()
            .sessions
            .workbench_cursor(&cookie, rejected, 0)
            .is_none()
    );
    let missing = events(
        &plane,
        &cookie,
        &csrf,
        &credential,
        json!({"scope":turn_scope(),"cursor":rejected}),
    )
    .await;
    assert_stream_end(missing, "cursor_unavailable").await;
}

#[tokio::test]
async fn workbench_cursor_refusals_withhold_foreign_page_and_scope_state() {
    let (plane, fixture) = workbench_plane(1);
    let (cookie, csrf, credential) = page(&plane).await;
    let mut response = events(
        &plane,
        &cookie,
        &csrf,
        &credential,
        json!({"scope":turn_scope()}),
    )
    .await;
    let cursor = line(&mut response).await["cursor"].clone();
    drop(response);
    let sibling = bind_page(&plane, &cookie, &csrf).await;
    let (foreign_cookie, foreign_csrf, foreign_credential) = page(&plane).await;
    let other_scope = WorkbenchEventScope::Turn {
        conversation_id: CONVERSATION,
        click_id: OTHER_CLICK,
    };
    let reads = fixture.reads.load(Ordering::SeqCst);

    for (cookie, csrf, page, scope) in [
        (&cookie, &csrf, &sibling, turn_scope()),
        (
            &foreign_cookie,
            &foreign_csrf,
            &foreign_credential,
            turn_scope(),
        ),
        (&cookie, &csrf, &credential, other_scope),
    ] {
        let refused = events(
            &plane,
            cookie,
            csrf,
            page,
            json!({"scope":scope,"cursor":cursor}),
        )
        .await;
        assert_stream_end(refused, "cursor_unavailable").await;
    }
    let missing = events(
        &plane,
        &cookie,
        &csrf,
        "invalid-page-credential",
        json!({"scope":turn_scope(),"cursor":cursor}),
    )
    .await;
    assert_eq!(missing.status(), 401);
    assert_eq!(
        json_body(missing).await["error"]["code"],
        "admin_session_invalid"
    );
    assert_eq!(fixture.reads.load(Ordering::SeqCst), reads);
}

#[tokio::test]
async fn workbench_evicted_cursor_requires_resynchronization() {
    let (plane, fixture) = workbench_plane(300);
    let (cookie, csrf, credential) = page(&plane).await;
    let mut first = events(
        &plane,
        &cookie,
        &csrf,
        &credential,
        json!({"scope":turn_scope()}),
    )
    .await;
    wait_reads(&fixture, 9).await;
    let original = line(&mut first).await["cursor"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    drop(first);
    assert!(
        plane
            .secrets()
            .sessions
            .workbench_cursor(&cookie, original, 0)
            .is_some()
    );
    let mut checkpoint = events(
        &plane,
        &cookie,
        &csrf,
        &credential,
        json!({"scope":turn_scope(),"start_at":"current"}),
    )
    .await;
    assert_eq!(line(&mut checkpoint).await["kind"], "checkpoint");
    drop(checkpoint);
    assert!(
        plane
            .secrets()
            .sessions
            .workbench_cursor(&cookie, original, 0)
            .is_none()
    );
    let evicted = events(
        &plane,
        &cookie,
        &csrf,
        &credential,
        json!({"scope":turn_scope(),"cursor":original}),
    )
    .await;
    assert_stream_end(evicted, "cursor_unavailable").await;
}

#[tokio::test]
async fn workbench_expired_page_refuses_renewal_and_ends_active_stream() {
    let (plane, fixture) = workbench_plane(2);
    let (cookie, csrf, credential) = page(&plane).await;
    let response = events(
        &plane,
        &cookie,
        &csrf,
        &credential,
        json!({"scope":turn_scope()}),
    )
    .await;
    wait_reads(&fixture, 1).await;
    fixture.owner(0).lease.set_test_deadline(Instant::now());
    let renewed = post(
        &plane,
        &cookie,
        &csrf,
        WORKBENCH_PAGE_RENEW_PATH,
        Some(&credential),
        json!({"schema":"airk.workbench.page-renew/1"}),
    )
    .await;
    assert_eq!(renewed.status(), 401);
    assert_eq!(
        json_body(renewed).await["error"]["code"],
        "admin_session_invalid"
    );
    assert_stream_end(response, "owner_ended").await;
}

#[tokio::test]
async fn workbench_page_renewal_leaves_admin_idle_and_sibling_deadline_unchanged() {
    let (plane, fixture) = workbench_plane(1);
    let (cookie, csrf, credential) = page(&plane).await;
    bind_page(&plane, &cookie, &csrf).await;
    let bound = fixture.owner(0).lease;
    let sibling = fixture.owner(1).lease;
    let original = Instant::now() + Duration::from_secs(10);
    bound.set_test_deadline(original);
    sibling.set_test_deadline(original);
    fixture.clock.store(4_000, Ordering::SeqCst);
    let response = post(
        &plane,
        &cookie,
        &csrf,
        WORKBENCH_PAGE_RENEW_PATH,
        Some(&credential),
        json!({"schema":"airk.workbench.page-renew/1"}),
    )
    .await;
    assert_eq!(response.status(), 200);
    assert!(
        bound
            .test_deadline()
            .is_some_and(|deadline| deadline > original)
    );
    assert_eq!(sibling.test_deadline(), Some(original));
    let session = plane
        .secrets()
        .sessions
        .facts(&[&cookie], &[&csrf], 4_000)
        .unwrap();
    assert_eq!(session.last_used_at_ms, 0);
}

#[tokio::test]
async fn workbench_prepare_caps_before_launch_and_reclaims_dead_owner_slot() {
    let (plane, fixture) = workbench_plane(1);
    let (cookie, csrf, credential) = page(&plane).await;
    bind_page(&plane, &cookie, &csrf).await;
    let prepare = || {
        post(
            &plane,
            &cookie,
            &csrf,
            WORKBENCH_PAGE_BOOTSTRAP_PATH,
            None,
            json!({"kind":"prepare"}),
        )
    };
    let capped = prepare().await;
    assert_eq!(capped.status(), 503);
    assert_eq!(
        json_body(capped).await["error"]["code"],
        "admin_stream_limit"
    );
    assert_eq!(fixture.launches.load(Ordering::SeqCst), 2);

    let first_owner = fixture.owner(0);
    first_owner.alive.store(false, Ordering::SeqCst);
    assert_eq!(prepare().await.status(), 200);
    assert_eq!(fixture.launches.load(Ordering::SeqCst), 3);
    assert_eq!(first_owner.lease.test_deadline(), None);
    let stale = events(
        &plane,
        &cookie,
        &csrf,
        &credential,
        json!({"scope":turn_scope()}),
    )
    .await;
    assert_eq!(stale.status(), 401);
}

#[test]
fn workbench_child_event_requires_the_original_parent_click() {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/split/i3/workbench_event_cases.json"
    ))
    .unwrap();
    let case = cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "reconnect_at_last_complete_cursor_only_observes")
        .unwrap();
    let mut event = case["expected"]["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["event"]["event"]["kind"] == "child")
        .unwrap()["event"]
        .clone();
    let admitted: WorkbenchNativeEvent = serde_json::from_value(event.clone()).unwrap();
    assert_eq!(admitted.scoped_sequence(&turn_scope(), OWNER).unwrap(), 5);
    event["event"]["child"]["parent_click_id"] = json!(OTHER_CLICK);
    let foreign: WorkbenchNativeEvent = serde_json::from_value(event).unwrap();
    assert!(foreign.scoped_sequence(&turn_scope(), OWNER).is_err());
}

#[tokio::test]
async fn workbench_i3_matches_the_i2_notice_and_turn_with_the_frame_codec() {
    let (plane, fixture) = workbench_plane(7);
    let (cookie, csrf, credential) = page(&plane).await;
    let notice = trail_notice();
    assert_eq!(notice.status, WorkbenchTrailStatus::Asserted);
    assert_eq!(
        notice.observation_kind,
        WorkbenchTrailObservationKind::AgentStatement
    );
    let projection = WorkbenchTrailReadRequest {
        index_id: notice.index_id,
        session_id: notice.session_id,
        cursor: None,
    };
    let scope = projection.scope();
    let indexed: IndexId = notice.index_id;
    let session: WorkbenchId = notice.session_id;
    let grant = SelectionScopeRef {
        owner: SelectionOwnerKind::Admin,
        grant_nonce: Incarnation::from_bytes([7; 16]),
        service_instance: fixture.service,
        scope_identity: Sha256Digest::from_bytes([8; 32]),
        catalog_revision: CatalogRevision::INITIAL,
    };
    let selection = WindowScopeSelection {
        namespace: fixture.service,
        expected_catalog_revision: CatalogRevision::INITIAL,
        index_ids: vec![indexed],
        project_ids: vec![],
    };
    assert!(
        plane
            .secrets()
            .sessions
            .set_grant(
                &cookie,
                secrets::Grant {
                    selection,
                    scope_identity: grant.scope_identity,
                    catalog_revision: CatalogRevision::INITIAL,
                    instance: fixture.service,
                    selection_ref: Some(grant),
                },
                0
            )
            .is_some()
    );
    let native = WorkbenchEventPage {
        events: vec![WorkbenchNativeEvent::Trail { notice }],
        snapshot: None,
        next: None,
        gap: false,
        tail: WorkbenchEventPosition {
            source_generation: fixture.service,
            scope: scope.clone(),
            after: 91,
            through: None,
        },
    };
    let outcome = projection
        .project(
            OWNER,
            SelectionScopeRef {
                owner: SelectionOwnerKind::Window,
                ..grant
            },
            native,
        )
        .unwrap();
    let mut encoded = Vec::new();
    airk_ipc::frame::write_frame_limited(
        &mut encoded,
        &json!({"id":session,"outcome":outcome}),
        65536,
    )
    .unwrap();
    let decoded: Value = airk_ipc::frame::read_frame_limited(&mut encoded.as_slice(), 65536)
        .unwrap()
        .unwrap();
    let mut i3 = post(
        &plane,
        &cookie,
        &csrf,
        "/admin/api/v1/events",
        Some(&credential),
        json!({"workbench":{"scope":scope}}),
    )
    .await;
    assert_eq!(i3.status(), 200);
    let delivered = line(&mut i3).await;
    assert_eq!(
        decoded["outcome"]["events"][0]["notice"],
        delivered["event"]["notice"]
    );
    drop(i3);
    let mut current = post(
        &plane,
        &cookie,
        &csrf,
        "/admin/api/v1/events",
        Some(&credential),
        json!({"workbench":{"scope":turn_scope(),"start_at":"current"}}),
    )
    .await;
    let delivered = line(&mut current).await;
    assert_eq!(delivered["kind"], "checkpoint");
    let WorkbenchEventSnapshot::Turn { turn } = turn_snapshot() else {
        panic!("retained turn");
    };
    let mut encoded = Vec::new();
    airk_ipc::frame::write_frame_limited(
        &mut encoded,
        &json!({"id":session,"outcome":{
            "status":"turn_read","turn":turn,"events":[],"next_cursor":null,"gap":false
        }}),
        65536,
    )
    .unwrap();
    let decoded: Value = airk_ipc::frame::read_frame_limited(&mut encoded.as_slice(), 65536)
        .unwrap()
        .unwrap();
    assert_eq!(decoded["outcome"]["turn"], delivered["snapshot"]["turn"]);
}
