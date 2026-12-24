// SPDX-License-Identifier: Apache-2.0
//! Who may read evidence from a page, what the page may name, and when a
//! reply stops.
use super::*;
use airk_core::{evidence_read::EvidenceOperation, read_scope::EvidenceBase};
use http_body_util::Full;
use serde_json::json;
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

pub(in crate::admin_plane) const PORT: u16 = 41234;
const READ: &str = "/admin/api/v1/call/evidence.read";
const EXPRESSION: &str = "/admin/api/v1/call/airk.search-expression/1";
const LOCATIONS: &str = "/admin/api/v1/call/evidence.locations";
const PRIVATE: &str = "pub fn settle_payout()";

struct PassDelivery;
impl ReadDeliveryGuard for PassDelivery {
    fn bindings_digest(&self) -> Sha256Digest {
        Sha256Digest::from_bytes([0; 32])
    }
    fn poll(&self, effect: &mut dyn FnMut() -> Poll<io::Result<usize>>) -> Poll<io::Result<usize>> {
        effect()
    }
}

fn plane(reader: BrowserEvidence) -> AdminPlane {
    AdminPlane::new(
        Arc::new(|_| Box::pin(async { panic!("evidence reached another control operation") })),
        Incarnation::from_bytes([9; 16]),
    )
    .with_delivery_guard_factory(Arc::new(|_| Ok(Arc::new(PassDelivery))))
    .with_browser_evidence(reader)
    .with_read_parent(parent())
}

/// The gateway makes one of these for each request.
pub(in crate::admin_plane) fn parent() -> ReadAttemptContext {
    ReadAttemptContext::new(
        Instant::now() + Duration::from_secs(120),
        Default::default(),
    )
}

fn search_body() -> Value {
    json!({
        "base": {"kind": "named", "name": "group:Payouts"},
        "operation": {"op": "search", "input": {"query": "settlement window"}}
    })
}

/// The written reply. The page must receive it unchanged.
fn written_reply() -> Value {
    json!({
        "status": "evidence_read",
        "reply": {
            "status": {
                "scope": "group:Payouts",
                "members": [{
                    "index_id": "idx_01010101010101010101010101010101",
                    "name": "Payments",
                    "revision": "airk-r1:02020202020202020202020202020202:4:0505050505050505050505050505050505050505050505050505050505050505"
                }],
                "selection": {"include": []},
                "coverage": "complete",
                "index_freshness": "current",
                "folders": [{
                    "index_id": "idx_01010101010101010101010101010101",
                    "describes": "folder",
                    "state": "current",
                    "checked_unix_ms": 5
                }]
            },
            "result": {"op": "search", "output": {
                "results": [{
                    "at": {
                        "index_id": "idx_01010101010101010101010101010101",
                        "source_root_id": "src_03030303030303030303030303030303",
                        "path": "src/payout.rs"
                    },
                    "path": "src/payout.rs",
                    "revision": "airk-r1:02020202020202020202020202020202:4:0505050505050505050505050505050505050505050505050505050505050505",
                    "content_hash": "04".repeat(32),
                    "category": "code",
                    "hit": "definition",
                    "text": PRIVATE
                }],
                "total": {"kind": "exact", "count": 1},
                "verification": [{
                    "at": {
                        "index_id": "idx_01010101010101010101010101010101",
                        "source_root_id": "src_03030303030303030303030303030303",
                        "path": "src/payout.rs"
                    },
                    "check": "matched"
                }]
            }},
            "context": {"scope": "0d".repeat(32), "publications": []}
        }
    })
}

fn found() -> ControlResponse {
    serde_json::from_value(written_reply()).expect("the written reply decodes")
}

pub(in crate::admin_plane) fn cookie() -> (&'static str, String) {
    static ISSUED: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    cookie_of(*ISSUED.get_or_init(system_clock))
}

fn cookie_of(issued_ms: u64) -> (&'static str, String) {
    ("cookie", access::test_cookie(issued_ms))
}

pub(in crate::admin_plane) fn post(
    path: &str,
    credential: (&str, String),
    body: String,
) -> Request<Full<Bytes>> {
    Request::post(path)
        .header("host", format!("127.0.0.1:{PORT}"))
        .header("origin", format!("http://127.0.0.1:{PORT}"))
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/json")
        .header("x-airk-request", "1")
        .header(credential.0, credential.1)
        .body(Full::new(Bytes::from(body)))
        .unwrap()
}

pub(in crate::admin_plane) async fn answer(
    plane: &AdminPlane,
    request: Request<Full<Bytes>>,
) -> (u16, Value) {
    answer_to(plane, request, PeerProof::SameUser).await
}

async fn answer_to(
    plane: &AdminPlane,
    request: Request<Full<Bytes>>,
    peer: PeerProof,
) -> (u16, Value) {
    let response = plane
        .handle(request, Some(ConnectionPeer::proven(peer)), PORT, false)
        .await;
    let status = response.status().as_u16();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&body).unwrap())
}

#[tokio::test]
async fn a_signed_in_page_names_a_base_and_receives_the_native_reply() {
    let plane = plane(Arc::new(|read, context| {
        let BrowserEvidenceRead::Read(request) = read else {
            panic!("a search is a read");
        };
        assert_eq!(
            request.base,
            EvidenceBase::Named {
                name: "group:Payouts".into()
            }
        );
        let EvidenceOperation::Search(input) = &request.operation else {
            panic!("a search");
        };
        assert_eq!(input.query, "settlement window");
        // The service names the client and the time. The page cannot.
        assert_eq!(request.usage_client, ClientFamily::Workbench);
        assert!(request.read_attempt.remaining_ns > 0);
        assert!(context.check_delivery_live().is_ok());
        Box::pin(async { found() })
    }));
    let (status, reply) = answer(&plane, post(READ, cookie(), search_body().to_string())).await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(
        reply,
        json!({
            "schema": "airk-admin/1",
            "ok": true,
            "operation": "evidence.read",
            "result": written_reply()
        })
    );
}

#[tokio::test]
async fn search_expression_requires_a_session_and_opens_no_evidence() {
    let plane = plane(Arc::new(|_, _| panic!("expression opened an index")));
    let body = json!({"op": "parse", "expr": "settlement kind:text"}).to_string();
    let bearer = ("authorization", format!("Bearer {TEST_SECRET}"));
    let (status, refused) = answer(&plane, post(EXPRESSION, bearer, body.clone())).await;
    assert_eq!(
        (status, refused["error"]["code"].as_str()),
        (401, Some("admin_session_invalid"))
    );
    let (status, answered) = answer(&plane, post(EXPRESSION, cookie(), body)).await;
    assert_eq!(status, 200, "{answered}");
    assert_eq!(answered["operation"], "airk.search-expression/1");
    assert_eq!(answered["result"]["reply"]["fields"]["query"], "settlement");
    assert_eq!(answered["result"]["reply"]["fields"]["kind"], "text");

    let bad = json!({"op": "parse", "expr": "private_sentinel not type:tests"}).to_string();
    let (status, answered) = answer(&plane, post(EXPRESSION, cookie(), bad)).await;
    assert_eq!(status, 200);
    assert!(answered["result"]["reply"]["error"].is_object());
    assert!(!answered.to_string().contains("private_sentinel"));
}

#[tokio::test]
async fn a_location_list_uses_the_same_admission_and_reply() {
    let reply = json!({
        "status": "location_tree",
        "reply": {
            "status": {"scope": "folder:Payments", "members": [], "selection": {"include": []}, "coverage": "complete"},
            "rows": [],
            "total": {"kind": "exact", "count": 0}
        }
    });
    let sent = reply.clone();
    let plane = plane(Arc::new(move |read, _| {
        let BrowserEvidenceRead::Locations(request) = read else {
            panic!("a location list");
        };
        assert_eq!(
            request.base,
            EvidenceBase::Workspace {
                path: "/work/payments".into()
            }
        );
        let response = serde_json::from_value(sent.clone()).unwrap();
        Box::pin(async move { response })
    }));
    let body = json!({"base": {"kind": "workspace", "path": "/work/payments"}}).to_string();
    let (status, answered) = answer(&plane, post(LOCATIONS, cookie(), body.clone())).await;
    assert_eq!(status, 200, "{answered}");
    assert_eq!(answered["operation"], "evidence.locations");
    assert_eq!(answered["result"], reply);

    let bearer = ("authorization", format!("Bearer {TEST_SECRET}"));
    let (status, refused) = answer(&plane, post(LOCATIONS, bearer, body)).await;
    assert_eq!(
        (status, refused["error"]["code"].as_str()),
        (401, Some("admin_session_invalid"))
    );
}

/// Every case stops before the reader runs, so no base is ever resolved.
#[tokio::test]
async fn nothing_but_an_admitted_session_reaches_the_reader() {
    let plane = plane(Arc::new(|_, _| {
        panic!("a refused request reached the reader")
    }));
    refuses_every_stranger(&plane, READ, &search_body().to_string()).await;
}

/// Who may not call `path`, with a body that an admitted session may send. The
/// handler behind the plane must fail the test when a request reaches it.
pub(in crate::admin_plane) async fn refuses_every_stranger(
    plane: &AdminPlane,
    path: &str,
    body: &str,
) {
    let body = || body.to_owned();
    let bearer = ("authorization", format!("Bearer {TEST_SECRET}"));
    let without = |name: &str| {
        let mut request = post(path, cookie(), body());
        request.headers_mut().remove(name);
        request
    };
    let with = |name: &'static str, value: &'static str| {
        let mut request = post(path, cookie(), body());
        request
            .headers_mut()
            .insert(name, http::HeaderValue::from_static(value));
        request
    };
    let mut get = post(path, cookie(), String::new());
    *get.method_mut() = http::Method::GET;
    get.headers_mut().remove("origin");
    for (case, request, peer, status, code) in [
        (
            "no session",
            without("cookie"),
            PeerProof::SameUser,
            401,
            "admin_session_invalid",
        ),
        (
            "a wrong cookie",
            with("cookie", "airk_local=wrong"),
            PeerProof::SameUser,
            401,
            "admin_session_invalid",
        ),
        // A program that holds the access secret has the pipe.
        (
            "a bearer",
            post(path, bearer, body()),
            PeerProof::SameUser,
            401,
            "admin_session_invalid",
        ),
        (
            "another page",
            with("origin", "http://elsewhere.invalid"),
            PeerProof::SameUser,
            403,
            "admin_origin_refused",
        ),
        (
            "no origin",
            without("origin"),
            PeerProof::SameUser,
            403,
            "admin_origin_refused",
        ),
        (
            "a cross-site fetch",
            with("sec-fetch-site", "cross-site"),
            PeerProof::SameUser,
            403,
            "admin_origin_refused",
        ),
        (
            "a simple form post",
            without("x-airk-request"),
            PeerProof::SameUser,
            400,
            "admin_malformed_request",
        ),
        (
            "another host name",
            with("host", "elsewhere.invalid"),
            PeerProof::SameUser,
            403,
            "admin_host_refused",
        ),
        (
            "another account",
            post(path, cookie(), body()),
            PeerProof::OtherUser,
            403,
            "admin_peer_refused",
        ),
        (
            "an unproven account",
            post(path, cookie(), body()),
            PeerProof::Unavailable,
            403,
            "admin_peer_refused",
        ),
        (
            "an address",
            get,
            PeerProof::SameUser,
            405,
            "admin_method_not_allowed",
        ),
    ] {
        let (found, reply) = answer_to(plane, request, peer).await;
        assert_eq!(
            (found, reply["error"]["code"].as_str()),
            (status, Some(code)),
            "{path}: {case}"
        );
    }
}

/// The page names what it wants to read. It cannot name who reads, for how
/// long, or as which program.
#[tokio::test]
async fn a_page_cannot_name_an_audience_a_client_or_a_time() {
    let plane = plane(Arc::new(|_, _| {
        panic!("a malformed request reached the reader")
    }));
    let with = |name: &str, value: Value| {
        let mut body = search_body();
        body[name] = value;
        body.to_string()
    };
    for body in [
        with("reader", json!("owner")),
        with("audience", json!("owner")),
        with("usage_client", json!("cli")),
        with("read_attempt", json!(null)),
        with("base", json!({"kind": "selection", "folders": []})),
        // The earlier form of a refresh, and a job that says more or says it twice.
        with("refresh", json!({"token": "airk-r1:x"})),
        with("refresh", json!("all")),
        with("refresh", {
            let mut job = refresh_job();
            job["proof"] = json!("a proof");
            json!([job])
        }),
        with("refresh", json!([refresh_job()])).replacen(
            "\"attempt\":1",
            "\"attempt\":1,\"attempt\":1",
            1,
        ),
        with("refresh", json!([refresh_job()])).replacen(
            "\"refresh\":",
            "\"refresh\":[],\"refresh\":",
            1,
        ),
        json!([search_body()]).to_string(),
        json!({"EvidenceRead": {"request": search_body()}}).to_string(),
        format!("{0}{0}", search_body()),
        "{}".to_owned(),
        "{".to_owned(),
        String::new(),
    ] {
        let (status, reply) = answer(&plane, post(READ, cookie(), body.clone())).await;
        assert_eq!(
            (status, reply["error"]["code"].as_str()),
            (400, Some("admin_malformed_request")),
            "{body}"
        );
    }
}

fn refresh_job() -> Value {
    json!({
        "index_id": "idx_01010101010101010101010101010101",
        "job_id": "08".repeat(32),
        "attempt": 1,
        "publication": "airk-r1:02020202020202020202020202020202:4:0505050505050505050505050505050505050505050505050505050505050505"
    })
}

/// Find names the refresh it waited for. The service judges the names.
#[tokio::test]
async fn a_search_may_name_the_refresh_that_it_waited_for() {
    let plane = plane(Arc::new(|read, _| {
        let BrowserEvidenceRead::Read(request) = read else {
            panic!("a search is a read");
        };
        assert_eq!(
            serde_json::to_value(&request.refresh).unwrap(),
            json!([refresh_job()])
        );
        Box::pin(async { found() })
    }));
    let mut body = search_body();
    body["refresh"] = json!([refresh_job()]);
    assert_eq!(
        answer(&plane, post(READ, cookie(), body.to_string()))
            .await
            .0,
        200
    );
}

/// The read, its custody and the last written byte share one deadline.
#[tokio::test]
async fn the_admitted_time_limit_covers_the_read_and_its_delivery() {
    for (path, limit, longest) in [
        (READ, Some(250), 250),
        (READ, None, 120_000),
        (LOCATIONS, Some(250), 250),
        (LOCATIONS, None, 120_000),
        // The read itself refuses a limit above its ceiling.
        (READ, Some(9_000_000), 125_000),
    ] {
        let seen: Arc<Mutex<Option<Instant>>> = Arc::default();
        let kept = seen.clone();
        let plane = plane(Arc::new(move |read, context| {
            let attempt = match &read {
                BrowserEvidenceRead::Read(request) => request.read_attempt,
                BrowserEvidenceRead::Locations(request) => request.read_attempt,
            };
            let left = context.deadline().saturating_duration_since(Instant::now());
            assert!(left <= Duration::from_millis(longest), "{left:?}");
            assert!(attempt.remaining_ns <= longest * 1_000_000);
            *kept.lock().unwrap() = Some(context.deadline());
            Box::pin(async { found() })
        }));
        let mut body = if path == READ {
            search_body()
        } else {
            json!({"base": {"kind": "workspace", "path": "/work/payments"}})
        };
        if let Some(limit) = limit {
            body["limits"] = json!({ "time_ms": limit });
        }
        let reply = plane
            .handle(
                post(path, cookie(), body.to_string()),
                Some(ConnectionPeer::proven(PeerProof::SameUser)),
                PORT,
                false,
            )
            .await;
        let delivery = reply.extensions().get::<ReplyDelivery>().unwrap();
        assert_eq!(delivery.deadline, *seen.lock().unwrap(), "{path} {limit:?}");
        assert!(delivery.deadline.is_some());
    }
}

/// The editor's protected entry and every other browser operation share one
/// table. The evidence rows answer only on their own route.
#[tokio::test]
async fn no_other_entry_serves_the_evidence_rows() {
    let plane = plane(Arc::new(|_, _| panic!("another entry reached the reader")));
    for operation in [
        local::EVIDENCE_READ_OPERATION,
        local::EVIDENCE_LOCATIONS_OPERATION,
    ] {
        for caller in [Caller::NativeOwner, Caller::Http] {
            let body = Full::new(Bytes::from(search_body().to_string()));
            let refused = plane
                .call(operation, Some(secrets::SERVICE_SPACE), body, caller)
                .await
                .err();
            assert_eq!(
                refused,
                Some(AdminCode::AdminMalformedRequest),
                "{operation}"
            );
        }
    }
}

async fn sign_out(plane: &AdminPlane) {
    let response = plane
        .handle(
            post(local::SESSION_LOGOUT, cookie(), String::new()),
            Some(ConnectionPeer::proven(PeerProof::SameUser)),
            PORT,
            false,
        )
        .await;
    assert_eq!(response.status(), 204);
}

#[tokio::test]
async fn signing_out_during_a_read_withholds_everything_it_found() {
    let slot: Arc<Mutex<Option<AdminPlane>>> = Arc::default();
    let own = slot.clone();
    let plane = plane(Arc::new(move |_, _| {
        let plane = own.lock().unwrap().clone().unwrap();
        Box::pin(async move {
            sign_out(&plane).await;
            found()
        })
    }));
    *slot.lock().unwrap() = Some(plane.clone());
    let (status, reply) = answer(&plane, post(READ, cookie(), search_body().to_string())).await;
    assert_eq!(status, 409);
    assert_eq!(reply["error"]["code"], "scoped_read_unavailable");
    assert!(!reply.to_string().contains(PRIVATE), "{reply}");
}

/// The gateway asks this same context before each write.
#[tokio::test]
async fn signing_out_ends_a_reply_that_is_still_being_written() {
    let slot: Arc<Mutex<Option<ReadAttemptContext>>> = Arc::default();
    let kept = slot.clone();
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = reads.clone();
    let plane = plane(Arc::new(move |_, context| {
        *kept.lock().unwrap() = Some(context);
        counted.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { found() })
    }));
    let ask = || post(READ, cookie(), search_body().to_string());
    assert_eq!(answer(&plane, ask()).await.0, 200);
    let context = slot.lock().unwrap().clone().unwrap();
    assert!(matches!(
        context.poll_delivery(&mut || Poll::Ready(Ok(7))),
        Poll::Ready(Ok(7))
    ));
    sign_out(&plane).await;
    assert!(matches!(
        context.poll_delivery(&mut || panic!("bytes left after the sign-out")),
        Poll::Ready(Err(error)) if error.kind() == io::ErrorKind::PermissionDenied
    ));
    // Its old cookie is refused, and so is every other one until then.
    assert_eq!(answer(&plane, ask()).await.0, 401);
    assert_eq!(reads.load(Ordering::SeqCst), 1);
}

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// The end of a session's age stops a reply like a sign-out does.
#[tokio::test]
async fn a_session_that_ends_during_a_stalled_reply_ends_the_reply() {
    let now = Arc::new(std::sync::atomic::AtomicU64::new(1_800_000_000_000));
    let slot: Arc<Mutex<Option<ReadAttemptContext>>> = Arc::default();
    let kept = slot.clone();
    let clock = now.clone();
    let plane = AdminPlane::with_sources(
        Arc::new(|_| Box::pin(async { panic!("evidence reached another control operation") })),
        Incarnation::from_bytes([9; 16]),
        Arc::new(move || clock.load(Ordering::SeqCst)),
        system_random(),
    )
    .with_delivery_guard_factory(Arc::new(|_| Ok(Arc::new(PassDelivery))))
    .with_browser_evidence(Arc::new(move |_, context| {
        *kept.lock().unwrap() = Some(context);
        Box::pin(async { found() })
    }))
    .with_read_parent(parent());
    let ask = || {
        let cookie = cookie_of(1_800_000_000_000);
        post(READ, cookie, search_body().to_string())
    };
    now.fetch_add(400 * DAY_MS - 1, Ordering::SeqCst);
    assert_eq!(answer(&plane, ask()).await.0, 200);
    let context = slot.lock().unwrap().clone().unwrap();
    assert!(matches!(
        context.poll_delivery(&mut || Poll::Ready(Ok(7))),
        Poll::Ready(Ok(7))
    ));
    now.fetch_add(1, Ordering::SeqCst);
    assert!(matches!(
        context.poll_delivery(&mut || panic!("bytes left after the session")),
        Poll::Ready(Err(error)) if error.kind() == io::ErrorKind::PermissionDenied
    ));
    assert_eq!(answer(&plane, ask()).await.0, 401);
}

#[tokio::test]
async fn a_native_refusal_keeps_its_code_details_and_retry() {
    let written = json!({
        "code": "registry_busy",
        "message": "AIRK is busy. Try again.",
        "retryable": true,
        "retry_after_ms": 250
    });
    let sent = written.clone();
    let plane = plane(Arc::new(move |_, _| {
        let error = serde_json::from_value(sent.clone()).unwrap();
        Box::pin(async move { ControlResponse::EvidenceReadFailed { error } })
    }));
    let (status, reply) = answer(&plane, post(READ, cookie(), search_body().to_string())).await;
    assert_eq!(status, 409);
    assert_eq!(
        reply,
        json!({
            "schema": "airk-admin/1",
            "ok": false,
            "error": {
                "code": "registry_busy",
                "class": "refused",
                "retryable": true,
                "retry_after_ms": 250,
                "native": {"status": "evidence_read_failed", "error": written}
            }
        })
    );
}

#[tokio::test]
async fn an_opening_answers_one_signed_in_page_and_then_nothing() {
    let plane = plane(Arc::new(|_, _| panic!("an opening is not a read")));
    let body = json!({"open": "0".repeat(32)}).to_string();
    let (status, reply) =
        answer(&plane, post(local::SESSION_OPENING, cookie(), body.clone())).await;
    assert_eq!(
        (status, &reply["result"]),
        (200, &json!({"opening": null})),
        "{reply}"
    );
    let bearer = ("authorization", format!("Bearer {TEST_SECRET}"));
    let (status, reply) = answer(&plane, post(local::SESSION_OPENING, bearer, body.clone())).await;
    assert_eq!(
        (status, reply["error"]["code"].as_str()),
        (401, Some("admin_session_invalid"))
    );
    // The opening's reply belongs to the session until its last byte.
    let parent = parent();
    let plane = plane.with_read_parent(parent.clone());
    let reply = plane
        .handle(
            post(local::SESSION_OPENING, cookie(), body),
            Some(ConnectionPeer::proven(PeerProof::SameUser)),
            PORT,
            false,
        )
        .await;
    assert_eq!(reply.status(), 200);
    assert!(parent.check_delivery_live().is_ok());
    sign_out(&plane).await;
    assert!(parent.check_delivery_live().is_err());
    let withheld = &reply.extensions().get::<ReplyDelivery>().unwrap().withheld;
    assert!(withheld.starts_with(b"HTTP/1.1 401 Unauthorized\r\n"));
}
