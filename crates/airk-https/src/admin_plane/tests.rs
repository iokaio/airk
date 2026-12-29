// SPDX-License-Identifier: Apache-2.0
//! Admin plane state and handler rules with a manual clock and fixed random
//! bytes; no listener, no sleeps.
mod preparation;
mod session_permit;
mod watch_state;
use super::*;
use airk_endpoint::admin_contract::MAX_SESSIONS;
use http_body_util::Full;
use secrets::{SESSION_ABSOLUTE_MS, SESSION_IDLE_MS};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicU8, AtomicU64, Ordering},
};

const PORT: u16 = 41234;
const MANIFEST: &str = include_str!("../../../airk-cli/admin-assets/manifest.json");

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A plane whose clock the test sets and whose random source yields
/// `[n; 32]` for n = 1, 2, 3, ….
fn plane(instance: u8) -> (AdminPlane, Arc<AtomicU64>) {
    let now = Arc::new(AtomicU64::new(0));
    let clock = now.clone();
    let counter = Arc::new(AtomicU8::new(0));
    let dispatch: Dispatch = Arc::new(|_| {
        Box::pin(async {
            anyhow::Result::<ControlResponse>::Err(anyhow::anyhow!("no service in unit tests"))
        })
    });
    let plane = AdminPlane::with_sources(
        dispatch,
        Incarnation::from_bytes([instance; 16]),
        Arc::new(move || clock.load(Ordering::SeqCst)),
        Arc::new(move || Some([counter.fetch_add(1, Ordering::SeqCst) + 1; 32])),
    );
    (plane, now)
}

#[test]
fn secret_text_is_canonical_unpadded_base64url() {
    assert_eq!(
        secrets::secret_text(&[1; 32]),
        "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE"
    );
    assert_eq!(
        secrets::secret_text(&[0xff; 32]),
        "__________________________________________8"
    );
    for byte in [0u8, 7, 0x80, 0xfe] {
        assert!(
            airk_core::native_admin::NativeAdminSessionSecret::new(
                secrets::secret_text(&[byte; 32]),
                secrets::secret_text(&[0; 32])
            )
            .is_ok()
        );
    }
}

/// Private native Admin validity survives the HTTP trust migration.
#[test]
fn sessions_expire_evict_and_bind_to_their_instance() {
    let mut sessions = secrets::Sessions::new(Incarnation::from_bytes([1; 16]));
    let minted = sessions.create(&[1; 32], &[2; 32], 0);
    let facts = sessions
        .facts(&[minted.cookie.as_str()], &[minted.csrf.as_str()], 1)
        .unwrap();
    assert!(facts.same_instance && facts.token_matches);
    // A wrong, missing or doubled token is a session without a matching token.
    let wrong = secrets::secret_text(&[3; 32]);
    assert!(
        !sessions
            .facts(&[minted.cookie.as_str()], &[wrong.as_str()], 1)
            .unwrap()
            .token_matches
    );
    assert!(
        !sessions
            .facts(&[minted.cookie.as_str()], &[], 1)
            .unwrap()
            .token_matches
    );
    // Zero or several admin cookies name no session.
    assert!(sessions.facts(&[], &[minted.csrf.as_str()], 1).is_none());
    assert!(
        sessions
            .facts(
                &[minted.cookie.as_str(), minted.cookie.as_str()],
                &[minted.csrf.as_str()],
                1
            )
            .is_none()
    );
    // Idle expiry, renewed only by `touch`.
    sessions.touch(&minted.cookie, SESSION_IDLE_MS - 1);
    assert!(
        sessions
            .facts(&[minted.cookie.as_str()], &[], 2 * SESSION_IDLE_MS - 2)
            .is_some()
    );
    assert!(
        sessions
            .facts(&[minted.cookie.as_str()], &[], 2 * SESSION_IDLE_MS - 1)
            .is_none()
    );
    // Absolute expiry, whatever the activity.
    let late = sessions.create(&[4; 32], &[5; 32], 0);
    let mut now = 0;
    while now + SESSION_IDLE_MS / 2 < SESSION_ABSOLUTE_MS {
        now += SESSION_IDLE_MS / 2;
        sessions.touch(&late.cookie, now);
    }
    assert!(sessions.facts(&[late.cookie.as_str()], &[], now).is_some());
    assert!(
        sessions
            .facts(&[late.cookie.as_str()], &[], SESSION_ABSOLUTE_MS)
            .is_none()
    );
    // At most 16; the oldest is evicted.
    let mut sessions = secrets::Sessions::new(Incarnation::from_bytes([1; 16]));
    let first = sessions.create(&[10; 32], &[11; 32], 0);
    for index in 0..MAX_SESSIONS as u8 {
        sessions.create(&[20 + index; 32], &[60 + index; 32], 1);
    }
    assert_eq!(sessions.len(), MAX_SESSIONS);
    assert!(sessions.facts(&[first.cookie.as_str()], &[], 2).is_none());
    // Logout removes exactly that session.
    let last = secrets::secret_text(&[20 + MAX_SESSIONS as u8 - 1; 32]);
    assert!(sessions.remove(&last));
    assert!(!sessions.remove(&last));
    assert_eq!(sessions.len(), MAX_SESSIONS - 1);
}

#[test]
fn every_manifest_entry_matches_its_embedded_bytes() {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    assert_eq!(manifest["schema"], "airk-admin-assets/1");
    let files = manifest["files"].as_object().unwrap();
    assert!(files.contains_key(assets::SHELL));
    assert_eq!(files.len(), assets::ADMIN_ASSETS.len());
    for (name, digest, content_type, bytes) in assets::ADMIN_ASSETS {
        let entry = &files[*name];
        assert_eq!(entry["sha256"], *digest, "{name}");
        assert_eq!(entry["content_type"], *content_type, "{name}");
        assert_eq!(hex(&Sha256::digest(bytes)), *digest, "{name}");
        assert!(contract::is_asset_name(name), "{name}");
    }
}

#[test]
fn the_reviewed_table_validates_and_names_control_methods() {
    let table = operations::table().unwrap();
    assert!(table.admin_row("service.health").is_some());
    assert!(table.admin_row("no.such_operation").is_none());
    for row in &table.operations {
        assert!(
            row.surfaces.contains(&contract::Surface::Admin)
                == table.admin_row(&row.operation).is_some()
        );
    }
    let health = serde_json::to_value(ControlMethod::Health).unwrap();
    assert!(operations::names("Health", &health));
    assert!(!operations::names("Resources", &health));
    let stop = json!({"lifecycle": {"action": "stop"}});
    assert!(operations::names("Lifecycle.Stop", &stop));
    assert!(!operations::names("Lifecycle.Restart", &stop));
    assert!(serde_json::from_value::<ControlMethod>(json!({"admin_launch_code":{}})).is_err());
}

#[test]
fn table_parsers_find_the_peer_end_of_the_connection() {
    let client: std::net::SocketAddrV4 = "127.0.0.1:50000".parse().unwrap();
    let server: std::net::SocketAddrV4 = "127.0.0.1:57421".parse().unwrap();
    // Two rows: the service's end (pid 7) and the client's end (pid 9).
    let row = |local: std::net::SocketAddrV4, remote: std::net::SocketAddrV4, pid: u32| {
        let mut bytes = Vec::new();
        bytes.extend(5u32.to_ne_bytes());
        bytes.extend(local.ip().octets());
        bytes.extend(local.port().to_be_bytes());
        bytes.extend([0, 0]);
        bytes.extend(remote.ip().octets());
        bytes.extend(remote.port().to_be_bytes());
        bytes.extend([0, 0]);
        bytes.extend(pid.to_ne_bytes());
        bytes
    };
    let mut table = 2u32.to_ne_bytes().to_vec();
    table.extend(row(server, client, 7));
    table.extend(row(client, server, 9));
    assert_eq!(peer::windows_owner_pid(&table, client, server), Some(9));
    assert_eq!(peer::windows_owner_pid(&table, server, client), Some(7));
    assert_eq!(peer::windows_owner_pid(&table[..30], client, server), None);
    let other: std::net::SocketAddrV4 = "127.0.0.1:50001".parse().unwrap();
    assert_eq!(peer::windows_owner_pid(&table, other, server), None);
    let address = |end: std::net::SocketAddrV4| {
        format!(
            "{:08X}:{:04X}",
            u32::from_ne_bytes(end.ip().octets()),
            end.port()
        )
    };
    let proc_table = format!(
        "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: {} {} 01 00000000:00000000 00:00000000 00000000  1000        0 1 1\n   1: {} {} 01 00000000:00000000 00:00000000 00000000  1001        0 2 1\n",
        address(server),
        address(client),
        address(client),
        address(server)
    );
    assert_eq!(
        peer::linux_peer_uid(&proc_table, client, server),
        Some(1001)
    );
    assert_eq!(
        peer::linux_peer_uid(&proc_table, server, client),
        Some(1000)
    );
    assert_eq!(peer::linux_peer_uid(&proc_table, other, server), None);
    let unowned = proc_table.replace("1001        0 2 1", "0        0 0 1");
    assert_eq!(peer::linux_peer_uid(&unowned, client, server), None);
}

#[test]
fn macos_own_socket_scan_proves_only_the_client_end() {
    use airk_endpoint::admin_contract::{PeerObservation, PeerProof, peer_proof};
    let client: std::net::SocketAddrV4 = "127.0.0.1:50000".parse().unwrap();
    let server: std::net::SocketAddrV4 = "127.0.0.1:57421".parse().unwrap();
    let other: std::net::SocketAddrV4 = "127.0.0.1:50001".parse().unwrap();
    let socket = |local, remote| peer::OwnSocket { local, remote };
    let service_end = socket(server, client);
    let client_end = socket(client, server);
    let found = |sockets: Vec<peer::OwnSocket>| peer::macos_found_among(sockets, client, server);
    assert_eq!(found(vec![service_end, client_end]), Some(true));
    // The same socket shared by two same-uid processes still proves it.
    assert_eq!(found(vec![client_end, client_end]), Some(true));
    // Only the service's own end: the browser socket is not the user's.
    assert_eq!(found(vec![service_end]), None);
    assert_eq!(
        found(vec![socket(other, server), socket(client, other)]),
        None
    );
    assert_eq!(found(Vec::new()), None);
    let proof = |found_among_service_user_sockets| {
        peer_proof(&PeerObservation::Macos {
            found_among_service_user_sockets,
        })
    };
    assert_eq!(proof(found(vec![client_end])), PeerProof::SameUser);
    assert_eq!(proof(found(vec![service_end])), PeerProof::Unavailable);
}

fn request(
    method: &str,
    target: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Request<Full<Bytes>> {
    let mut builder = Request::builder()
        .method(method)
        .uri(target)
        .header("x-airk-request", "1");
    if !headers.iter().any(|(name, _)| *name == "authorization") {
        builder = builder.header("authorization", format!("Bearer {TEST_SECRET}"));
    }
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    builder
        .body(Full::new(Bytes::from(body.to_owned())))
        .unwrap()
}

const HOST: (&str, &str) = ("host", "127.0.0.1:41234");
const ORIGIN: (&str, &str) = ("origin", "http://127.0.0.1:41234");
const JSON: (&str, &str) = ("content-type", "application/json");

async fn answer(
    plane: &AdminPlane,
    request: Request<Full<Bytes>>,
    proof: PeerProof,
) -> (u16, http::HeaderMap, Bytes) {
    let response = if let Some(PrivateSlot(slot, proof)) =
        request.extensions().get::<PrivateSlot>().cloned()
    {
        let admitted = plane
            .secrets()
            .sessions
            .native_permit(&slot, &proof, (plane.clock)())
            .is_some();
        if !admitted {
            refusal(AdminCode::AdminSessionInvalid)
        } else {
            let operation = request
                .uri()
                .path()
                .strip_prefix("/admin/api/v1/call/")
                .unwrap()
                .to_owned();
            plane
                .call(
                    &operation,
                    Some(&slot),
                    request.into_body(),
                    // The private slot is a native owner session.
                    Caller::NativeOwner,
                )
                .await
                .unwrap_or_else(refusal)
        }
    } else {
        plane
            .handle(request, Some(ConnectionPeer::proven(proof)), PORT, false)
            .await
    };
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, body)
}

fn code_of(body: &Bytes) -> String {
    let value: Value = serde_json::from_slice(body).unwrap();
    value["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// Mint a private native slot for the post-admission I1 proof tests.
fn private_slot(plane: &AdminPlane) -> (String, String) {
    // Leave the retained mutation and recovery fixture identities at their
    // independently specified positions in the deterministic test sequence.
    let _fixture_serial = (plane.random)().unwrap();
    let first = (plane.random)().unwrap();
    let second = (plane.random)().unwrap();
    let minted = plane
        .secrets()
        .sessions
        .create(&first, &second, (plane.clock)());
    (minted.cookie, minted.csrf)
}

#[derive(Clone)]
struct PrivateSlot(String, String);

#[tokio::test]
async fn static_routes_require_a_local_credential_and_carry_the_contract_headers() {
    let (plane, _) = plane(1);
    let (status, _, refusal) = answer(
        &plane,
        request("GET", "/admin/", &[HOST], ""),
        PeerProof::Unavailable,
    )
    .await;
    assert_eq!(
        (status, code_of(&refusal).as_str()),
        (403, "admin_peer_refused")
    );
    let (status, headers, body) = answer(
        &plane,
        request("GET", "/admin/manage/folders", &[HOST], ""),
        PeerProof::SameUser,
    )
    .await;
    assert_eq!(status, 200);
    for (name, value) in contract::response_headers(ResponseKind::Shell) {
        assert_eq!(headers[name], value, "{name}");
    }
    assert_eq!(&body[..], assets::find(assets::SHELL).unwrap().bytes);
    let localhost_host = format!("localhost:{PORT}");
    let localhost_origin = format!("http://localhost:{PORT}");
    let numeric_origin = format!("http://127.0.0.1:{PORT}");
    for (origin, expected) in [(&localhost_origin, 200), (&numeric_origin, 403)] {
        let (status, _, _) = answer(
            &plane,
            request(
                "GET",
                "/admin/manage/folders",
                &[("host", &localhost_host), ("origin", origin)],
                "",
            ),
            PeerProof::SameUser,
        )
        .await;
        assert_eq!(status, expected);
    }
    for (method, target) in [
        ("GET", "/admin/launch"),
        ("POST", "/admin/api/v1/session"),
        ("POST", "/admin/api/v1/events"),
        ("POST", "/admin/api/v1/workbench/bootstrap"),
        ("POST", "/admin/api/v1/workbench/renew"),
    ] {
        let (status, headers, reply) = answer(
            &plane,
            request(method, target, &[HOST, ORIGIN, JSON], "{}"),
            PeerProof::SameUser,
        )
        .await;
        assert_eq!(
            (status, code_of(&reply).as_str()),
            (404, "admin_not_found"),
            "{target}"
        );
        assert!(!headers.contains_key("set-cookie"));
    }
    let (status, _, body) = answer(
        &plane,
        request("GET", "/admin/assets/missing.js", &[HOST], ""),
        PeerProof::SameUser,
    )
    .await;
    assert_eq!((status, code_of(&body).as_str()), (404, "admin_not_found"));
    // Static routes refuse the wrong Bearer credential.
    let (status, _, body) = answer(
        &plane,
        request("GET", "/admin/", &[HOST, ("authorization", "Bearer x")], ""),
        PeerProof::SameUser,
    )
    .await;
    assert_eq!(
        (status, code_of(&body).as_str()),
        (401, "admin_bearer_refused")
    );
}

#[tokio::test]
async fn every_page_is_the_shell_and_observes_the_owner_and_origin_fences() {
    let (plane, _) = plane(1);
    for path in [
        "/admin",
        "/admin/",
        "/admin/workbench",
        "/admin/manage/folders",
        "/admin/manage/groups",
        "/admin/manage/diagnostics",
        "/admin/manage/agents",
        "/admin/manage/usage",
        "/admin/help",
        "/admin/help/getting-started",
    ] {
        let (status, headers, body) = answer(
            &plane,
            request("GET", path, &[HOST, ORIGIN], ""),
            PeerProof::SameUser,
        )
        .await;
        assert_eq!(status, 200, "{path}");
        assert_eq!(&body[..], assets::find(assets::SHELL).unwrap().bytes);
        for (name, value) in contract::response_headers(ResponseKind::Shell) {
            assert_eq!(headers[name], value);
        }
    }
    let path = "/admin/manage/folders";
    for (peer, headers, code) in [
        (
            PeerProof::OtherUser,
            vec![HOST, ORIGIN],
            "admin_peer_refused",
        ),
        (
            PeerProof::Unavailable,
            vec![HOST, ORIGIN],
            "admin_peer_refused",
        ),
        (
            PeerProof::SameUser,
            vec![HOST, ("origin", "http://localhost:41234")],
            "admin_origin_refused",
        ),
        (
            PeerProof::SameUser,
            vec![HOST, ("authorization", "Bearer wrong")],
            "admin_bearer_refused",
        ),
    ] {
        let (status, _, body) = answer(&plane, request("GET", path, &headers, ""), peer).await;
        assert!(matches!(status, 401 | 403), "{path} {status}");
        assert_eq!(code_of(&body), code);
    }
}

/// A bookmark of an earlier release opens the landing page once. Nothing of
/// the old address is kept, and a browser may ask again later.
#[tokio::test]
async fn an_address_of_an_earlier_release_leads_to_the_landing_page() {
    let (plane, _) = plane(1);
    for path in [
        "/admin/spaces/service/manage/index-library",
        "/admin/spaces/prj_11111111111111111111111111111111/workbench/records",
        "/admin/spaces/prj_11111111111111111111111111111111/workbench/search?q=payout%20window",
        "/admin/spaces",
    ] {
        for credential in [("authorization", ""), ("cookie", "airk_local=wrong")] {
            let mut headers = vec![HOST];
            if credential.0 == "cookie" {
                headers.push(credential);
            }
            let (status, headers, body) = answer(
                &plane,
                request("GET", path, &headers, ""),
                PeerProof::SameUser,
            )
            .await;
            assert_eq!((status, body.len()), (303, 0), "{path}");
            assert_eq!(headers["location"], "/admin/");
            assert!(!headers.contains_key("set-cookie"));
        }
        let (status, _, body) = answer(
            &plane,
            request("GET", path, &[HOST], ""),
            PeerProof::OtherUser,
        )
        .await;
        assert_eq!(
            (status, code_of(&body).as_str()),
            (403, "admin_peer_refused")
        );
    }
}

/// No page and no extension calls these operations. The browser and the
/// editor's protected entry both answer that the operation is unknown.
#[tokio::test]
async fn an_operation_without_a_client_is_unknown_to_both_entries() {
    let (plane, sent, _) = scripted_plane(Vec::new());
    let (cookie, csrf) = private_slot(&plane);
    for operation in [
        "search.call",
        "search.select_scope",
        "usage.document",
        "logs.project_recent",
        "workbench.client_inventory",
        "events.page",
        "indexes.configure",
        "jobs.retry",
        "catalog.policy_resume",
    ] {
        let path = format!("/admin/api/v1/call/{operation}");
        for call in [
            request("POST", &path, &[HOST, ORIGIN, JSON], "{}"),
            api_call(&cookie, &csrf, operation, "{}"),
        ] {
            let (status, _, body) = answer(&plane, call, PeerProof::SameUser).await;
            assert_eq!(
                (status, code_of(&body).as_str()),
                (404, "admin_operation_unknown"),
                "{operation}"
            );
        }
    }
    assert!(sent.lock().unwrap().is_empty());
}

/// Sixteen API calls run at once. The next one is told to come back, and a
/// finished call returns its place.
#[tokio::test]
async fn the_request_budget_bounds_api_calls_and_returns_with_each_reply() {
    let (plane, _, _) = scripted_plane(vec![Some(ControlResponse::ClientErrorRecorded {})]);
    let mut permits: Vec<_> = (0..16)
        .map(|_| plane.admit_admin_request().unwrap())
        .collect();
    let health = || {
        request(
            "POST",
            "/admin/api/v1/call/service.health",
            &[HOST, ORIGIN, JSON],
            "\"health\"",
        )
    };
    let (status, _, body) = answer(&plane, health(), PeerProof::SameUser).await;
    assert_eq!(
        (status, code_of(&body).as_str()),
        (503, "admin_stream_limit")
    );
    permits.pop();
    let (status, _, _) = answer(&plane, health(), PeerProof::SameUser).await;
    assert_eq!(status, 200);
    assert!(plane.admit_admin_request().is_ok());
}

#[tokio::test]
async fn browser_settings_mutation_refuses_before_prepared_custody() {
    let (plane, sent, _) = r04_recovery_plane(vec![]);
    for method in [
        json!({"prepared":"01010101010101010101010101010101"}),
        json!({"agent_settings_apply":{"request":{}}}),
    ] {
        let (status, _, body) = answer(
            &plane,
            request(
                "POST",
                "/admin/api/v1/call/agents.settings_apply",
                &[HOST, ORIGIN, JSON],
                &method.to_string(),
            ),
            PeerProof::SameUser,
        )
        .await;
        assert_eq!(
            (status, code_of(&body).as_str()),
            (409, "settings_owner_required")
        );
    }
    assert!(sent.lock().unwrap().is_empty());
}

#[test]
fn native_answers_keep_the_complete_response() {
    let read = |response: HttpResponse| async move {
        let status = response.status().as_u16();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice::<Value>(&body).unwrap())
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let (status, envelope) = runtime.block_on(read(native(
        "agents.verify",
        ControlResponse::Failure {
            code: "registry_busy".into(),
        },
    )));
    assert_eq!(status, 409);
    assert_eq!(
        envelope["error"],
        json!({"code": "registry_busy", "class": "refused", "retryable": true,
            "native": {"status": "failure", "code": "registry_busy"}})
    );
    let envelope: FailureEnvelope = serde_json::from_value(envelope).unwrap();
    envelope.validate().unwrap();
    let (status, envelope) = runtime.block_on(read(native(
        "agents.verify",
        ControlResponse::AgentRefused {
            message: "native HTTPS endpoint is not available".into(),
        },
    )));
    assert_eq!(
        (status, envelope["error"]["code"].as_str()),
        (409, Some("agent_refused"))
    );
    // A typed retry keeps its own delay.
    let (status, envelope) = runtime.block_on(read(native(
        "agents.verify",
        ControlResponse::registry_busy(),
    )));
    assert_eq!(status, 409);
    assert_eq!(
        envelope["error"],
        json!({"code": "registry_busy", "class": "refused", "retryable": true, "retry_after_ms": 100,
            "native": {"status": "retry", "code": "registry_busy", "retry_after_ms": 100}})
    );
    let (status, envelope) = runtime.block_on(read(native(
        "service.health",
        ControlResponse::ClientErrorRecorded {},
    )));
    assert_eq!(status, 200);
    assert_eq!(
        envelope["result"],
        json!({"status": "client_error_recorded"})
    );
    let envelope: SuccessEnvelope = serde_json::from_value(envelope).unwrap();
    envelope.validate().unwrap();
}

/// The index the fake catalog check grants.
const GRANTED_INDEX: &str = "idx_01010101010101010101010101010101";

/// A plane whose dispatch records every method and answers from `script`
/// (`None` is a lost reply), and whose catalog check grants exactly
/// `GRANTED_INDEX` at the revision `catalog` holds, with identity `[0x5c; 32]`.
fn scripted_plane(
    script: Vec<Option<ControlResponse>>,
) -> (AdminPlane, Arc<Mutex<Vec<Value>>>, Arc<AtomicU64>) {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let script = Arc::new(Mutex::new(VecDeque::from(script)));
    let log = sent.clone();
    let dispatch: Dispatch = Arc::new(move |method: ControlMethod| {
        log.lock()
            .unwrap()
            .push(serde_json::to_value(&method).unwrap());
        let answer = script.lock().unwrap().pop_front().flatten();
        Box::pin(async move { answer.ok_or_else(|| anyhow::anyhow!("reply lost")) })
    });
    let catalog = Arc::new(AtomicU64::new(12));
    let current = catalog.clone();
    let check: ScopeCheck = Arc::new(move |selection: WindowScopeSelection, _| {
        let revision = current.load(Ordering::SeqCst);
        Box::pin(async move {
            let granted = selection.index_ids.len() == 1
                && selection.index_ids[0].to_string() == GRANTED_INDEX
                && selection.expected_catalog_revision.get() == revision;
            if granted {
                Ok((
                    Sha256Digest::from_bytes([0x5c; 32]),
                    selection.expected_catalog_revision,
                ))
            } else {
                Err("scoped_read_unavailable".to_owned())
            }
        })
    });
    let counter = Arc::new(AtomicU8::new(0));
    let plane = AdminPlane::with_sources(
        dispatch,
        Incarnation::from_bytes([1; 16]),
        Arc::new(|| 0),
        Arc::new(move || Some([counter.fetch_add(1, Ordering::SeqCst) + 1; 32])),
    )
    .with_scope_check(check);
    (plane, sent, catalog)
}

fn api_call(cookie: &str, csrf: &str, operation: &str, body: &str) -> Request<Full<Bytes>> {
    let mut call = request(
        "POST",
        &format!("/admin/api/v1/call/{operation}"),
        &[HOST, ORIGIN, JSON],
        body,
    );
    call.extensions_mut()
        .insert(PrivateSlot(cookie.into(), csrf.into()));
    call
}

async fn envelope(plane: &AdminPlane, request: Request<Full<Bytes>>) -> (u16, Value) {
    // Existing workflow cases retain their semantic assertions while speaking
    // the explicit R17 protocol. Raw initial-ack/once-only observations live in
    // preparation.rs and call handle directly without this helper.
    let operation = request
        .uri()
        .path()
        .strip_prefix("/admin/api/v1/call/")
        .map(str::to_owned);
    let slot = request.extensions().get::<PrivateSlot>().cloned();
    let (status, _, body) = answer(plane, request, PeerProof::SameUser).await;
    let reply: Value = serde_json::from_slice(&body).unwrap();
    if status == 200
        && operation.as_deref().is_some_and(|operation| {
            matches!(
                operation,
                "recovery.plan_create" | "service.stop" | "service.restart"
            )
        })
        && let Ok(ack) =
            serde_json::from_value::<contract::MutationPreparation>(reply["result"].clone())
    {
        let PrivateSlot(cookie, csrf) = slot.expect("workflow has a private slot");
        let operation = operation.unwrap();
        let retained = ack.preparation;
        let (status, _, bytes) = answer(
            plane,
            api_call(
                &cookie,
                &csrf,
                &operation,
                &json!({"prepared":retained}).to_string(),
            ),
            PeerProof::SameUser,
        )
        .await;
        let retained_reply: Value = serde_json::from_slice(&bytes).unwrap();
        if retained_reply["ok"] == true || retained_reply["error"]["class"] == "refused" {
            let (ack_status, _, ack_bytes) = answer(
                plane,
                api_call(
                    &cookie,
                    &csrf,
                    &operation,
                    &json!({"acknowledged":retained}).to_string(),
                ),
                PeerProof::SameUser,
            )
            .await;
            assert_eq!(
                ack_status,
                200,
                "explicit client retention acknowledgment: {}",
                String::from_utf8_lossy(&ack_bytes)
            );
        }
        return (status, retained_reply);
    }
    (status, reply)
}

/// The 32-slot custody test deliberately uses the post-admission call seam:
/// the separate HTTP budget is 16 and has its own actual-handler regression.
async fn custody_envelope(
    plane: &AdminPlane,
    cookie: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let response = plane
        .call(
            operation,
            Some(cookie),
            Full::new(Bytes::from(body.to_string())),
            Caller::Http,
        )
        .await
        .unwrap_or_else(refusal);
    let status = response.status().as_u16();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let reply: Value = serde_json::from_slice(&bytes).unwrap();
    if let Ok(ack) =
        serde_json::from_value::<contract::MutationPreparation>(reply["result"].clone())
    {
        let retained = ack.preparation;
        let response = plane
            .call(
                operation,
                Some(cookie),
                Full::new(Bytes::from(json!({"prepared":retained}).to_string())),
                Caller::Http,
            )
            .await
            .unwrap_or_else(refusal);
        let status = response.status().as_u16();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        return (status, serde_json::from_slice(&bytes).unwrap());
    }
    (status, reply)
}

#[tokio::test]
async fn admin_cannot_apply_workbench_owner_settings() {
    let (plane, sent, _) = scripted_plane(Vec::new());
    let (cookie, csrf) = private_slot(&plane);
    let owner = "settings_owner_required";
    let removed = "settings_unknown_key";
    for (change, code) in [
        (json!({"key":"workbench.childLimit","value":8}), removed),
        (json!({"key":"tools.related.enabled","value":true}), owner),
        (
            json!({"key":"workbench.records.activity.capture","value":"full_text"}),
            removed,
        ),
        (
            json!({"key":"workbench.records.reviewNote.retention"}),
            removed,
        ),
        (
            json!({"key":"workbench.readWork.loopbackFullText","value":true}),
            removed,
        ),
    ] {
        let (status, reply) = envelope(
            &plane,
            api_call(
                &cookie,
                &csrf,
                "agents.settings_apply",
                &json!({"agent_settings_apply":{"request":{
                    "expected_revision":"absent",
                    "changes":[change]
                }}})
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, ErrorClass::Refused.status(), "{reply}");
        assert_eq!(error_code(&reply), code);
    }
    assert!(sent.lock().unwrap().is_empty());
}

fn error_code(reply: &Value) -> String {
    reply["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

#[tokio::test]
async fn mutations_answer_with_a_server_generated_request() {
    let (plane, sent, _) = scripted_plane(vec![Some(ControlResponse::ClientErrorRecorded {})]);
    let (cookie, csrf) = private_slot(&plane);
    let pause = json!({"pause": {"project": "ab".repeat(32), "paused": true}});
    let (status, reply) = envelope(
        &plane,
        api_call(&cookie, &csrf, "indexes.pause", &pause.to_string()),
    )
    .await;
    assert_eq!(status, 200, "{reply}");
    let reply: SuccessEnvelope = serde_json::from_value(reply).unwrap();
    reply.validate().unwrap();
    let request = reply.request.unwrap();
    // The native slot fixture consumes draws 1–3. The request nonce is draw 4.
    assert_eq!(request.nonce, "04".repeat(16));
    assert_eq!(request.state, contract::RequestState::Completed);
    assert_eq!(*sent.lock().unwrap(), [pause]);
    // A browser never supplies a key: refused before anything is sent.
    let lifecycle = json!({"lifecycle": {"action": "stop", "caller": "c1".repeat(16)}});
    let restart = json!({"lifecycle": {"action": "restart",
        "key": {"namespace": "0a".repeat(16), "epoch": 1, "nonce": "c2".repeat(16)}}});
    for (operation, body) in [("service.stop", lifecycle), ("service.restart", restart)] {
        let (status, reply) = envelope(
            &plane,
            api_call(&cookie, &csrf, operation, &body.to_string()),
        )
        .await;
        assert_eq!(
            (status, error_code(&reply).as_str()),
            (400, "admin_malformed_request")
        );
    }
    assert_eq!(sent.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn keyed_mutations_fill_the_key_from_the_service_epoch() {
    let (plane, sent, _) = scripted_plane(vec![
        Some(ControlResponse::RequestEpoch {
            namespace: Incarnation::from_bytes([0x0a; 16]),
            epoch: 7,
        }),
        // A refusal under the key: no request in the envelope.
        Some(ControlResponse::Failure {
            code: "lifecycle_request_in_progress".into(),
        }),
    ]);
    let (cookie, csrf) = private_slot(&plane);
    let (status, reply) = envelope(
        &plane,
        api_call(
            &cookie,
            &csrf,
            "service.stop",
            r#"{"lifecycle":{"action":"stop"}}"#,
        ),
    )
    .await;
    assert_eq!(status, 409, "{reply}");
    assert_eq!(error_code(&reply), "lifecycle_request_in_progress");
    let sent = sent.lock().unwrap();
    assert_eq!(sent[0], json!("request_epoch"));
    // Caller 4 and nonce 5 come from the service's random source.
    assert_eq!(
        sent[1],
        json!({"lifecycle": {"action": "stop", "caller": "04".repeat(16),
            "key": {"namespace": "0a".repeat(16), "epoch": 7, "nonce": "05".repeat(16)}}})
    );
}

/// The reviewed mapping (contracts §4.3 amendment), written out by hand.
#[test]
fn rows_without_a_control_method_follow_the_reviewed_mapping() {
    use operations::{MAPPINGS, Served, served};
    let expected: [(&str, Served); 17] = [
        ("LogsExport", Served::Equivalent("Logs")),
        ("IndexStatus", Served::Local),
        ("EvidenceRead", Served::Local),
        ("LocationTree", Served::Local),
        ("SearchExpression", Served::Local),
        ("AgentsStatus", Served::Local),
        ("AgentsConfig", Served::Local),
        ("AgentsTest", Served::Local),
        ("AgentsPreview", Served::Local),
        ("AgentsApply", Served::Local),
        ("Startup", Served::Local),
        ("StartupSet", Served::Local),
        ("SkillsList", Served::Local),
        ("SkillsPreview", Served::Local),
        ("SkillsApply", Served::Local),
        ("SkillsCompare", Served::Local),
        ("AgentUsage", Served::Local),
    ];
    assert_eq!(MAPPINGS, expected);
    // A name is a `ControlMethod` variant when decoding it fails for a
    // reason other than an unknown variant.
    let is_variant = |method: &str| {
        let variant = operations::snake(method.split('.').next().unwrap());
        let mut object = serde_json::Map::new();
        object.insert(variant.clone(), json!({}));
        [Value::String(variant), Value::Object(object)]
            .into_iter()
            .any(|body| match serde_json::from_value::<ControlMethod>(body) {
                Ok(_) => true,
                Err(error) => !error.to_string().contains("unknown variant"),
            })
    };
    let table = operations::table().unwrap();
    for row in &table.operations {
        if !row.surfaces.contains(&contract::Surface::Admin) {
            continue;
        }
        match served(&row.method) {
            Served::Direct => assert!(is_variant(&row.method), "{}", row.operation),
            Served::Equivalent(method) => {
                assert!(!is_variant(&row.method), "{}", row.operation);
                assert!(is_variant(method), "{}", row.operation);
            }
            // These local rows have native counterparts but still use their own Admin handlers.
            Served::Local => assert_eq!(
                is_variant(&row.method),
                matches!(
                    row.operation.as_str(),
                    "evidence.read" | "evidence.locations" | "indexes.status"
                ),
                "{}",
                row.operation
            ),
        }
    }
}

#[tokio::test]
async fn mapped_rows_are_served_by_their_mapping() {
    let (plane, sent, _) = scripted_plane(vec![Some(ControlResponse::Failure {
        code: "logs_unavailable".into(),
    })]);
    let (cookie, csrf) = private_slot(&plane);
    // logs.export is Logs.
    let logs = json!({"logs": {"limit": 10}});
    let (status, _) = envelope(
        &plane,
        api_call(&cookie, &csrf, "logs.export", &logs.to_string()),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(*sent.lock().unwrap(), [logs]);
    assert_eq!(sent.lock().unwrap().len(), 1);
}

fn epoch(epoch: u64) -> ControlResponse {
    ControlResponse::RequestEpoch {
        namespace: Incarnation::from_bytes([0x0a; 16]),
        epoch,
    }
}

const SET: &str = "prj_02020202020202020202020202020202";

#[tokio::test]
async fn reviews_keep_the_request_identity_in_the_session() {
    // The preview's and the receipt's native answers stand in as successes.
    let (plane, sent, _) = scripted_plane(vec![
        Some(epoch(7)),
        Some(epoch(1)),
        Some(epoch(2)),
        Some(epoch(3)),
    ]);
    let (cookie, csrf) = private_slot(&plane);
    let rename = json!({"operation": "rename_project", "id": SET,
        "expected_definition_revision": 1, "name": "Docs"});
    let preview = json!({"catalog_preview": {"request": {
        "expected_catalog_revision": 3, "operation": rename}}});
    let (status, reply) = envelope(
        &plane,
        api_call(&cookie, &csrf, "catalog.preview", &preview.to_string()),
    )
    .await;
    assert_eq!(status, 200, "{reply}");
    let reply: SuccessEnvelope = serde_json::from_value(reply).unwrap();
    reply.validate().unwrap();
    // The native slot fixture consumes draws 1–3. Caller, nonce and token use draws 4–6.
    assert_eq!(reply.review.as_deref(), Some("06".repeat(16).as_str()));
    let identity = json!({"caller": "04".repeat(16),
        "key": {"namespace": "0a".repeat(16), "epoch": 7, "nonce": "05".repeat(16)}});
    assert_eq!(
        sent.lock().unwrap()[1]["catalog_preview"]["request"]["key"],
        identity["key"]
    );
    // Apply under the token: the session's identity, nothing from the browser.
    let apply = json!({"method": {"catalog_apply": {"request": {
        "expected_catalog_revision": 3, "operation": rename},
        "preview_digest": "3c".repeat(32)}}, "review": "06".repeat(16)});
    let (status, reply) = envelope(
        &plane,
        api_call(&cookie, &csrf, "catalog.apply", &apply.to_string()),
    )
    .await;
    assert_eq!(status, 200, "{reply}");
    let applied = sent.lock().unwrap()[2]["catalog_apply"]["request"].clone();
    assert_eq!(applied["caller"], identity["caller"]);
    assert_eq!(applied["key"], identity["key"]);
    // The receipt reads the same identity.
    let receipt = json!({"method": {"catalog_receipt": {}}, "review": "06".repeat(16)});
    let (status, _) = envelope(
        &plane,
        api_call(&cookie, &csrf, "catalog.receipt", &receipt.to_string()),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        sent.lock().unwrap()[3],
        json!({"catalog_receipt": identity})
    );
    // Refused before anything is sent: an unknown or missing token, a
    // browser-named key, a bare body on a review row.
    let unknown = json!({"method": {"catalog_receipt": {}}, "review": "07".repeat(16)});
    let missing = json!({"method": {"catalog_receipt": {}}});
    let named = json!({"method": {"catalog_receipt": {"caller": "04".repeat(16)}},
        "review": "06".repeat(16)});
    for (body, code) in [
        (unknown, "admin_review_unknown"),
        (missing, "admin_review_unknown"),
        (named, "admin_malformed_request"),
        (json!({"catalog_receipt": {}}), "admin_malformed_request"),
    ] {
        let (status, reply) = envelope(
            &plane,
            api_call(&cookie, &csrf, "catalog.receipt", &body.to_string()),
        )
        .await;
        assert_eq!((status, error_code(&reply).as_str()), (400, code), "{body}");
    }
    assert_eq!(sent.lock().unwrap().len(), 4);
    // Another session never sees this session's token.
    let (other_cookie, other_csrf) = private_slot(&plane);
    let receipt = json!({"method": {"catalog_receipt": {}}, "review": "06".repeat(16)});
    let (status, reply) = envelope(
        &plane,
        api_call(
            &other_cookie,
            &other_csrf,
            "catalog.receipt",
            &receipt.to_string(),
        ),
    )
    .await;
    assert_eq!(
        (status, error_code(&reply).as_str()),
        (400, "admin_review_unknown")
    );
    assert_eq!(sent.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn destructive_calls_need_the_typed_target_name() {
    let (plane, sent, _) = scripted_plane(vec![
        Some(ControlResponse::ClientErrorRecorded {}),
        // The delete's preview (epoch, answer), then its target read: the
        // catalog no longer finds the index set, so nothing can be confirmed.
        Some(epoch(7)),
        Some(epoch(1)),
        Some(ControlResponse::Failure {
            code: "catalog_entity_unknown".into(),
        }),
        // The same delete after a change elsewhere: the read refuses the
        // reviewed revision, which is not a wrong name (UT-028).
        Some(ControlResponse::Failure {
            code: "catalog_revision_changed".into(),
        }),
    ]);
    let (cookie, csrf) = private_slot(&plane);
    let id = "3b".repeat(32);
    let execute = |text: Option<&str>| {
        let mut body = json!({"method": {"plan_execute": {"id": id, "preview": "3c".repeat(32),
            "allow_fallback": false}}});
        if let Some(text) = text {
            body["confirm_text"] = json!(text);
        }
        body.to_string()
    };
    let long = "x".repeat(257);
    for (text, status, code) in [
        (None, 400, "admin_confirmation_mismatch"),
        (Some("3b3b3b3b3b3c"), 400, "admin_confirmation_mismatch"),
        (Some(long.as_str()), 400, "admin_malformed_request"),
    ] {
        let (got, reply) = envelope(
            &plane,
            api_call(&cookie, &csrf, "recovery.plan_execute", &execute(text)),
        )
        .await;
        assert_eq!((got, error_code(&reply).as_str()), (status, code));
    }
    assert!(sent.lock().unwrap().is_empty());
    let (status, reply) = envelope(
        &plane,
        api_call(
            &cookie,
            &csrf,
            "recovery.plan_execute",
            &execute(Some("3b3b3b3b3b3b")),
        ),
    )
    .await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(sent.lock().unwrap().len(), 1);
    // A catalog delete reads the target first; a missing target refuses.
    let operation = json!({"operation": "delete_project", "id": SET,
        "expected_definition_revision": 1, "expected_scope_revision": 1,
        "expected_defaults_revision": 1});
    let preview = json!({"catalog_preview": {"request": {
        "expected_catalog_revision": 3, "operation": operation}}});
    let (status, reply) = envelope(
        &plane,
        api_call(&cookie, &csrf, "catalog.preview", &preview.to_string()),
    )
    .await;
    assert_eq!(status, 200, "{reply}");
    // Plan execution drew nonce 4; the preview caller 5, nonce 6, token 7.
    assert_eq!(reply["review"], json!("07".repeat(16)));
    let delete = json!({"method": {"catalog_apply": {"request": {
        "expected_catalog_revision": 3, "operation": operation},
        "preview_digest": "3c".repeat(32)}}, "review": "07".repeat(16), "confirm_text": "Docs"});
    let (status, reply) = envelope(
        &plane,
        api_call(&cookie, &csrf, "catalog.apply", &delete.to_string()),
    )
    .await;
    assert_eq!(
        (status, error_code(&reply).as_str()),
        (400, "admin_confirmation_mismatch")
    );
    let (status, reply) = envelope(
        &plane,
        api_call(&cookie, &csrf, "catalog.apply", &delete.to_string()),
    )
    .await;
    assert_eq!(
        (status, error_code(&reply).as_str()),
        (409, "catalog_revision_changed")
    );
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 5, "only the two reads were sent: {sent:?}");
    assert_eq!(
        sent[3],
        json!({"catalog_detail": {"entity": {"kind": "project", "id": SET},
            "expected_catalog_revision": 3}})
    );
}

#[test]
fn redaction_removes_only_the_issued_identity() {
    let key = json!({"namespace": "0a".repeat(16), "epoch": 7, "nonce": "05".repeat(16)});
    let other = json!({"namespace": "0a".repeat(16), "epoch": 7, "nonce": "09".repeat(16)});
    let mut value = json!({"draft": {"request": {"caller": "04".repeat(16), "key": key,
        "name": "Docs"}, "review_digest": "3c".repeat(32)},
        "history": [{"caller": "08".repeat(16), "key": other}]});
    let caller = mutations::redact(&mut value, &key);
    assert_eq!(caller, Some(json!("04".repeat(16))));
    assert_eq!(
        value,
        json!({"draft": {"request": {"name": "Docs"}, "review_digest": "3c".repeat(32)},
            "history": [{"caller": "08".repeat(16), "key": other}]})
    );
}

const NATIVE_OUTCOMES: &str = include_str!("../../../../fixtures/split/i3/native_outcomes.json");

fn r04_fixture() -> Value {
    let fixture: Value = serde_json::from_str(NATIVE_OUTCOMES).unwrap();
    assert_eq!(fixture["schema"], "airk.split.admin.native-outcomes/1");
    fixture
}

fn r04_case(name: &str) -> Value {
    r04_fixture()["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("missing reviewed native outcome {name}"))
        .clone()
}

fn r04_response(value: &Value) -> ControlResponse {
    let response: ControlResponse = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(serde_json::to_value(&response).unwrap(), *value);
    response
}

fn r04_assert_outcome(status: u16, reply: &Value, expected: &Value) {
    assert_eq!(status, expected["http"].as_u64().unwrap() as u16, "{reply}");
    assert_eq!(reply["ok"], expected["ok"], "{reply}");
    assert!(
        reply.get("review").is_none(),
        "an outcome is not a new review: {reply}"
    );
    if expected["ok"] == true {
        assert_eq!(reply["result"], expected["native"]);
        assert_eq!(reply["request"]["state"], expected["request_state"]);
        assert_eq!(reply["request"]["nonce"], expected["request_nonce"]);
        let decoded: SuccessEnvelope = serde_json::from_value(reply.clone()).unwrap();
        decoded.validate().unwrap();
    } else {
        assert!(
            reply.get("request").is_none(),
            "unknown/refused never completes: {reply}"
        );
        assert!(reply.get("result").is_none());
        assert_eq!(reply["error"]["code"], expected["code"]);
        assert_eq!(reply["error"]["class"], expected["class"]);
        assert_eq!(reply["error"]["retryable"], expected["retryable"]);
        assert_eq!(reply["error"]["native"], expected["native"]);
        let decoded: FailureEnvelope = serde_json::from_value(reply.clone()).unwrap();
        decoded.validate().unwrap();
    }
}

async fn r04_through_handler(name: &str) {
    let fixture = r04_fixture();
    let case = r04_case(name);
    let reviewed = case["route"] == "review";
    let mut script = Vec::new();
    if reviewed {
        script.push(Some(epoch(7)));
        script.push(Some(r04_response(&fixture["review"]["response"])));
    }
    script.push(Some(r04_response(&case["response"])));
    let (plane, sent, _) = scripted_plane(script);
    let (cookie, csrf) = private_slot(&plane);
    if reviewed {
        let (status, preview) = envelope(
            &plane,
            api_call(
                &cookie,
                &csrf,
                "catalog.preview",
                &fixture["review"]["body"].to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{preview}");
        assert_eq!(preview["review"], "06".repeat(16));
    }
    let body = if reviewed {
        &fixture["review"]["apply"]
    } else {
        &case["body"]
    };
    let (status, reply) = envelope(
        &plane,
        api_call(
            &cookie,
            &csrf,
            case["operation"].as_str().unwrap(),
            &body.to_string(),
        ),
    )
    .await;
    if reviewed {
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 3, "no replay of a native terminal answer");
        assert_eq!(
            sent[2]["catalog_apply"]["request"]["caller"],
            "04".repeat(16)
        );
        assert_eq!(
            sent[2]["catalog_apply"]["request"]["key"],
            json!({"namespace": "0a".repeat(16), "epoch": 7, "nonce": "05".repeat(16)})
        );
    } else {
        assert_eq!(*sent.lock().unwrap(), [case["body"].clone()]);
    }
    r04_assert_outcome(status, &reply, &case["expect"]);
}

#[test]
fn r04_native_outcome_fixture_has_the_independent_case_roster() {
    let fixture = r04_fixture();
    // Opt-in fixture emission uses the owning Rust identity primitive and
    // native request serialization. It does not derive resolution/redaction
    // expectations from the adapter under test or qualify persisted lineage.
    if std::env::var_os("AIRK_WRITE_ADMIN_NATIVE_OUTCOMES").is_some_and(|value| value == "1") {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/split/i3/native_outcomes.json");
        std::fs::write(path, serde_json::to_string_pretty(&fixture).unwrap() + "\n").unwrap();
    }
    let names: Vec<&str> = fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| case["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "catalog_unknown",
            "source_change_busy",
            "job_accepted",
            "catalog_completed"
        ]
    );
}

#[tokio::test]
async fn r04_catalog_unknown_is_not_a_completed_admin_mutation() {
    r04_through_handler("catalog_unknown").await;
}

#[tokio::test]
async fn r04_source_change_busy_is_not_a_completed_admin_mutation() {
    r04_through_handler("source_change_busy").await;
}

#[tokio::test]
async fn r04_pending_job_keeps_accepted_admin_progress() {
    r04_through_handler("job_accepted").await;
}

#[tokio::test]
async fn r04_completed_catalog_mutation_redacts_the_restored_review_identity() {
    r04_through_handler("catalog_completed").await;
}

#[tokio::test]
async fn r04_generated_unknown_redacts_identity_without_issuing_a_review() {
    let fixture = r04_fixture();
    let case = r04_case("catalog_unknown");
    let (plane, sent, _) =
        scripted_plane(vec![Some(epoch(7)), Some(r04_response(&case["response"]))]);
    let (cookie, csrf) = private_slot(&plane);
    let (status, reply) = envelope(
        &plane,
        api_call(
            &cookie,
            &csrf,
            "catalog.preview",
            &fixture["review"]["body"].to_string(),
        ),
    )
    .await;
    assert_eq!(sent.lock().unwrap().len(), 2);
    r04_assert_outcome(status, &reply, &case["expect"]);
}

#[tokio::test]
async fn r04_unknown_apply_keeps_the_existing_receipt_identity_without_replay() {
    let fixture = r04_fixture();
    let case = r04_case("catalog_unknown");
    let (plane, sent, _) = scripted_plane(vec![
        Some(epoch(7)),
        Some(r04_response(&fixture["review"]["response"])),
        Some(r04_response(&case["response"])),
        Some(ControlResponse::CatalogReceipt {
            receipt: None,
            fence: None,
        }),
    ]);
    let (cookie, csrf) = private_slot(&plane);
    let (status, preview) = envelope(
        &plane,
        api_call(
            &cookie,
            &csrf,
            "catalog.preview",
            &fixture["review"]["body"].to_string(),
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(preview["review"], "06".repeat(16));
    let (status, reply) = envelope(
        &plane,
        api_call(
            &cookie,
            &csrf,
            "catalog.apply",
            &fixture["review"]["apply"].to_string(),
        ),
    )
    .await;
    r04_assert_outcome(status, &reply, &case["expect"]);
    let receipt = json!({"method": {"catalog_receipt": {}}, "review": "06".repeat(16)});
    let (status, reply) = envelope(
        &plane,
        api_call(&cookie, &csrf, "catalog.receipt", &receipt.to_string()),
    )
    .await;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(
        reply["result"],
        json!({"status": "catalog_receipt", "receipt": null})
    );
    assert_eq!(
        sent.lock().unwrap().len(),
        4,
        "receipt lookup does not replay apply"
    );
    assert_eq!(
        sent.lock().unwrap()[3],
        json!({"catalog_receipt": {
            "caller": "04".repeat(16),
            "key": {"namespace": "0a".repeat(16), "epoch": 7, "nonce": "05".repeat(16)}
        }})
    );
}

/// The body of a mutation that is prepared before it is submitted.
const PREPARED: &str = "service.stop";

fn r04_prepared_body() -> Value {
    json!({"lifecycle": {"action": "stop"}})
}

fn r04_unknown_metadata() -> ControlResponse {
    // finalize_catalog_response emits this actual native answer when an
    // accepted catalog mutation cannot finish live reconciliation.
    ControlResponse::Failure {
        code: "catalog_metadata_saved_outcome_unknown".into(),
    }
}

fn r04_recovery_plane(
    script: Vec<Option<ControlResponse>>,
) -> (AdminPlane, Arc<Mutex<Vec<Value>>>, Arc<AtomicU64>) {
    let (mut plane, sent, _) = scripted_plane(script);
    let clock = Arc::new(AtomicU64::new(0));
    let observed = clock.clone();
    plane.clock = Arc::new(move || observed.load(Ordering::SeqCst));
    (plane, sent, clock)
}

fn r04_handle(status: u16, reply: &Value, native: bool) -> String {
    assert_eq!(status, 503, "{reply}");
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["class"], "unavailable");
    assert_eq!(reply["error"]["retryable"], false);
    assert!(reply.get("request").is_none());
    assert!(reply.get("result").is_none());
    if native {
        assert_eq!(
            reply["error"]["code"],
            "catalog_metadata_saved_outcome_unknown"
        );
        assert_eq!(
            reply["error"]["native"],
            json!({"status": "failure", "code": "catalog_metadata_saved_outcome_unknown"})
        );
    } else {
        assert_eq!(reply["error"]["code"], "service_request_outcome_unknown");
        assert!(
            reply["error"].get("native").is_none(),
            "lost replies invent no native evidence"
        );
    }
    let token = reply["review"]
        .as_str()
        .expect("an unknown mutation keeps the handle of its preparation");
    assert_eq!(token.len(), 32);
    let decoded: FailureEnvelope = serde_json::from_value(reply.clone()).unwrap();
    decoded.validate().unwrap();
    token.to_owned()
}

/// The handle of a lost change asks about that change and nothing else.
#[tokio::test]
async fn r04_an_unknown_change_keeps_its_custody_without_replay() {
    for lost in [false, true] {
        let mut script = vec![Some(epoch(7))];
        if lost {
            script.extend([None, None]);
        } else {
            script.push(Some(r04_unknown_metadata()));
        }
        let (plane, sent, _) = r04_recovery_plane(script);
        let (cookie, csrf) = private_slot(&plane);
        let (status, reply) = envelope(
            &plane,
            api_call(&cookie, &csrf, PREPARED, &r04_prepared_body().to_string()),
        )
        .await;
        let token = r04_handle(status, &reply, !lost);
        assert_eq!(plane.secrets().sessions.review_count(&cookie), 1);
        let sent_before = sent.lock().unwrap().len();
        if lost {
            let sent = sent.lock().unwrap();
            assert_eq!(sent.len(), 3);
            assert_eq!(
                sent[1], sent[2],
                "native resend retains the exact original identity"
            );
        }
        // It is no review of another change.
        let mut mutation = r04_fixture()["review"]["apply"].clone();
        mutation["review"] = json!(token);
        let (status, reply) = envelope(
            &plane,
            api_call(&cookie, &csrf, "catalog.apply", &mutation.to_string()),
        )
        .await;
        assert_eq!(
            (status, error_code(&reply).as_str()),
            (400, "admin_review_unknown")
        );
        let recover = json!({"recover": token}).to_string();
        let (foreign_cookie, foreign_csrf) = private_slot(&plane);
        let (status, reply) = envelope(
            &plane,
            api_call(&foreign_cookie, &foreign_csrf, PREPARED, &recover),
        )
        .await;
        assert_eq!(
            (status, error_code(&reply).as_str()),
            (400, "admin_review_unknown")
        );
        let (status, reply) = envelope(&plane, api_call(&cookie, &csrf, PREPARED, &recover)).await;
        assert_eq!(r04_handle(status, &reply, false), token);
        assert_eq!(plane.secrets().sessions.review_count(&cookie), 1);
        assert_eq!(
            sent.lock().unwrap().len(),
            sent_before,
            "asking again never repeats the change"
        );
    }
}

#[tokio::test]
async fn r04_recovery_capacity_refuses_before_another_generated_effect() {
    let mut script = Vec::new();
    for _ in 0..=contract::MAX_REVIEWS_PER_SESSION {
        script.extend([Some(epoch(7)), Some(r04_unknown_metadata())]);
    }
    let (plane, sent, _) = r04_recovery_plane(script);
    let (cookie, csrf) = private_slot(&plane);
    for _ in 0..contract::MAX_REVIEWS_PER_SESSION {
        let (status, reply) = envelope(
            &plane,
            api_call(&cookie, &csrf, PREPARED, &r04_prepared_body().to_string()),
        )
        .await;
        r04_handle(status, &reply, true);
    }
    let (status, reply) = envelope(
        &plane,
        api_call(&cookie, &csrf, PREPARED, &r04_prepared_body().to_string()),
    )
    .await;
    assert_eq!(
        (status, error_code(&reply).as_str()),
        (409, "admin_review_capacity")
    );
    assert!(reply.get("review").is_none());
    assert_eq!(
        plane.secrets().sessions.review_count(&cookie),
        contract::MAX_REVIEWS_PER_SESSION
    );
    assert_eq!(
        sent.lock()
            .unwrap()
            .iter()
            .filter(|method| method.get("lifecycle").is_some())
            .count(),
        contract::MAX_REVIEWS_PER_SESSION
    );
}

#[tokio::test]
async fn r04_competing_pending_reservations_refuse_before_the_extra_effect() {
    let effects = Arc::new(AtomicU64::new(0));
    let observed = effects.clone();
    let (entered, mut entered_rx) = tokio::sync::mpsc::unbounded_channel();
    let (release, waiting) = tokio::sync::watch::channel(false);
    let dispatch: Dispatch = Arc::new(move |method| {
        if matches!(method, ControlMethod::RequestEpoch) {
            return Box::pin(async { Ok(epoch(7)) });
        }
        assert!(matches!(method, ControlMethod::Lifecycle { .. }));
        let n = observed.fetch_add(1, Ordering::SeqCst);
        let mut waiting = waiting.clone();
        let entered = entered.clone();
        Box::pin(async move {
            if n < contract::MAX_REVIEWS_PER_SESSION as u64 {
                entered.send(()).unwrap();
                waiting.wait_for(|released| *released).await.unwrap();
            }
            Ok(r04_unknown_metadata())
        })
    });
    let sequence = Arc::new(AtomicU8::new(0));
    let plane = Arc::new(AdminPlane::with_sources(
        dispatch,
        Incarnation::from_bytes([1; 16]),
        Arc::new(|| 0),
        Arc::new(move || Some([sequence.fetch_add(1, Ordering::SeqCst) + 1; 32])),
    ));
    let (cookie, _) = private_slot(&plane);
    let mut tasks = Vec::new();
    for _ in 0..contract::MAX_REVIEWS_PER_SESSION {
        let plane = plane.clone();
        let cookie = cookie.clone();
        tasks.push(tokio::spawn(async move {
            custody_envelope(&plane, &cookie, PREPARED, r04_prepared_body()).await
        }));
    }
    for _ in 0..contract::MAX_REVIEWS_PER_SESSION {
        tokio::time::timeout(std::time::Duration::from_secs(5), entered_rx.recv())
            .await
            .unwrap()
            .unwrap();
    }
    let held = plane.secrets().sessions.review_count(&cookie);
    let extra = custody_envelope(&plane, &cookie, PREPARED, r04_prepared_body()).await;
    release.send(true).unwrap();
    let mut replies = Vec::new();
    for task in tasks {
        replies.push(task.await.unwrap());
    }
    assert_eq!(
        held,
        contract::MAX_REVIEWS_PER_SESSION,
        "each in-flight generated call already owns its custody slot"
    );
    assert_eq!(
        effects.load(Ordering::SeqCst),
        contract::MAX_REVIEWS_PER_SESSION as u64
    );
    assert_eq!(
        (extra.0, error_code(&extra.1).as_str()),
        (409, "admin_review_capacity")
    );
    for (status, reply) in replies {
        r04_handle(status, &reply, true);
    }
}

#[tokio::test]
async fn r04_ordinary_preview_pressure_never_evicts_pinned_recovery() {
    let fixture = r04_fixture();
    let mut script = vec![Some(epoch(7)), Some(r04_unknown_metadata())];
    for _ in 0..=contract::MAX_REVIEWS_PER_SESSION {
        script.extend([
            Some(epoch(7)),
            Some(r04_response(&fixture["review"]["response"])),
        ]);
    }
    let (plane, sent, _) = r04_recovery_plane(script);
    let (cookie, csrf) = private_slot(&plane);
    let (status, reply) = envelope(
        &plane,
        api_call(&cookie, &csrf, PREPARED, &r04_prepared_body().to_string()),
    )
    .await;
    let token = r04_handle(status, &reply, true);
    for _ in 0..=contract::MAX_REVIEWS_PER_SESSION {
        let (status, preview) = envelope(
            &plane,
            api_call(
                &cookie,
                &csrf,
                "catalog.preview",
                &fixture["review"]["body"].to_string(),
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "ordinary previews still evict ordinary previews: {preview}"
        );
    }
    let recover = json!({"recover": token}).to_string();
    let (status, reply) = envelope(&plane, api_call(&cookie, &csrf, PREPARED, &recover)).await;
    assert_eq!(
        r04_handle(status, &reply, false),
        token,
        "a pinned change survives ordinary review pressure"
    );
    assert_eq!(
        plane.secrets().sessions.review_count(&cookie),
        contract::MAX_REVIEWS_PER_SESSION
    );
    assert_eq!(
        sent.lock().unwrap().len(),
        2 + 2 * (contract::MAX_REVIEWS_PER_SESSION + 1)
    );
}

#[tokio::test]
async fn r04_normal_success_releases_reservation_for_ordinary_eviction() {
    let fixture = r04_fixture();
    let mut script = Vec::new();
    for _ in 0..contract::MAX_REVIEWS_PER_SESSION {
        script.extend([
            Some(epoch(7)),
            Some(ControlResponse::ClientErrorRecorded {}),
        ]);
    }
    script.extend([
        Some(epoch(7)),
        Some(r04_response(&fixture["review"]["response"])),
    ]);
    let (plane, _, _) = r04_recovery_plane(script);
    let (cookie, csrf) = private_slot(&plane);
    for _ in 0..contract::MAX_REVIEWS_PER_SESSION {
        let (status, reply) = envelope(
            &plane,
            api_call(&cookie, &csrf, PREPARED, &r04_prepared_body().to_string()),
        )
        .await;
        assert_eq!(status, 200, "{reply}");
        assert_eq!(reply["request"]["state"], "completed");
    }
    let (status, preview) = envelope(
        &plane,
        api_call(
            &cookie,
            &csrf,
            "catalog.preview",
            &fixture["review"]["body"].to_string(),
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "normal success must not leave its custody pinned: {preview}"
    );
    assert_eq!(
        plane.secrets().sessions.review_count(&cookie),
        contract::MAX_REVIEWS_PER_SESSION
    );
}

#[tokio::test]
async fn r04_no_effect_refusal_releases_its_reserved_review_slot() {
    let mut script = Vec::new();
    for _ in 0..contract::MAX_REVIEWS_PER_SESSION {
        script.extend([
            Some(epoch(7)),
            Some(ControlResponse::Failure {
                code: "key_conflict".into(),
            }),
        ]);
    }
    script.extend([Some(epoch(7)), Some(r04_unknown_metadata())]);
    let (plane, _, _) = r04_recovery_plane(script);
    let (cookie, csrf) = private_slot(&plane);
    for _ in 0..contract::MAX_REVIEWS_PER_SESSION {
        let (status, reply) = envelope(
            &plane,
            api_call(&cookie, &csrf, PREPARED, &r04_prepared_body().to_string()),
        )
        .await;
        assert_eq!((status, error_code(&reply).as_str()), (409, "key_conflict"));
        assert!(reply.get("review").is_none());
        assert_eq!(plane.secrets().sessions.review_count(&cookie), 0);
    }
    let (status, reply) = envelope(
        &plane,
        api_call(&cookie, &csrf, PREPARED, &r04_prepared_body().to_string()),
    )
    .await;
    r04_handle(status, &reply, true);
    assert_eq!(plane.secrets().sessions.review_count(&cookie), 1);
}

#[tokio::test]
async fn r04_recovery_handle_lifetime_follows_its_session_and_service() {
    for end in ["expiry", "logout", "service_end", "restart"] {
        let (plane, sent, now) =
            r04_recovery_plane(vec![Some(epoch(7)), Some(r04_unknown_metadata())]);
        let (cookie, csrf) = private_slot(&plane);
        let (status, reply) = envelope(
            &plane,
            api_call(&cookie, &csrf, PREPARED, &r04_prepared_body().to_string()),
        )
        .await;
        let token = r04_handle(status, &reply, true);
        match end {
            "expiry" => {
                now.store(SESSION_IDLE_MS, Ordering::SeqCst);
            }
            "logout" => {
                assert!(plane.secrets().sessions.remove(&cookie));
            }
            "service_end" | "restart" => plane.end(),
            _ => unreachable!(),
        }
        let recover = json!({"recover": token}).to_string();
        let (status, reply) = if end == "restart" {
            let (restarted, _) = self::plane(2);
            envelope(&restarted, api_call(&cookie, &csrf, PREPARED, &recover)).await
        } else {
            envelope(&plane, api_call(&cookie, &csrf, PREPARED, &recover)).await
        };
        assert_eq!(
            (status, error_code(&reply).as_str()),
            (401, "admin_session_invalid"),
            "{end}"
        );
        assert_eq!(plane.secrets().sessions.review_count(&cookie), 0, "{end}");
        assert_eq!(
            sent.lock().unwrap().len(),
            2,
            "an ended session sends nothing: {end}"
        );
    }
}

#[tokio::test]
async fn r04_actual_setup_apply_and_receipt_preserve_data_but_not_session_identity() {
    use airk_core::catalog_setup::{
        IndexSetupDraft, IndexSetupReceipt, IndexSetupRequest, SetupSource, SetupStage,
        SetupStorageAction, setup_index_id, setup_source_ids,
    };
    use airk_core::service::{CatalogOutcomeObservation, ProjectRegistration, RequestKey};
    use airk_core::size_exclusions::{SizeCheck, SourceSize};
    let registration = ProjectRegistration::new(
        "/fiction/docs".into(),
        "/fiction/index".into(),
        "docs".into(),
    )
    .unwrap();
    let request = IndexSetupRequest {
        // Setup's native caller is not the unused caller draw of a
        // selection.key-only generate rule; it must come from the reply.
        caller: "c1".repeat(16).parse().unwrap(),
        key: RequestKey {
            namespace: "0a".repeat(16).parse().unwrap(),
            epoch: 7,
            nonce: "05".repeat(16).parse().unwrap(),
        },
        expected_catalog_revision: CatalogRevision::try_from(3).unwrap(),
        name: "Docs".into(),
        registration: registration.clone(),
        sources: vec![SetupSource {
            canonical_path: "/fiction/docs".into(),
            aliases: vec![],
            owner: true,
        }],
        setup_watch: false,
        exclusions: vec![],
        moves: None,
        generated_files: None,
    };
    let request_digest = request.identity().unwrap();
    let draft = IndexSetupDraft::new(
        request.clone(),
        SetupStorageAction::CreateMissingLeaf,
        Sha256Digest::from_bytes([0x3d; 32]),
    )
    .unwrap();
    let receipt = IndexSetupReceipt {
        schema: 1,
        operation_id: airk_core::catalog_management::catalog_operation_id(
            request.caller,
            &request.key,
        )
        .unwrap(),
        request: request.clone(),
        request_digest,
        index_id: setup_index_id(&request).unwrap(),
        source_ids: setup_source_ids(&request).unwrap(),
        stage: SetupStage::Reserved,
        catalog_revision: CatalogRevision::try_from(4).unwrap(),
        source_revision: CatalogRevision::INITIAL,
        preparation: None,
        completion: None,
        legacy_adoption: None,
        generated_files: None,
    };
    receipt.validate().unwrap();
    // Independently state the complete public projection. Native fixture
    // builders above establish valid digested identities, not redaction rules.
    let public_request = json!({"expected_catalog_revision": 3, "name": "Docs",
        "registration": {"binding": registration.binding, "root": "/fiction/docs", "data_root": "/fiction/index", "collection": "docs"},
        "sources": [{"canonical_path": "/fiction/docs", "aliases": [], "owner": true}], "setup_watch": false});
    let public_receipt = json!({"schema": 1, "operation_id": receipt.operation_id,
        "request": public_request, "request_digest": request_digest, "index_id": receipt.index_id,
        "source_ids": receipt.source_ids, "stage": "reserved", "catalog_revision": 4, "source_revision": 1,
        "preparation": null, "completion": null});
    let apply = json!({"method": {"catalog_index_setup_apply": {"draft": {
        "schema": 1, "request": public_request, "storage_action": "create_missing_leaf", "review_digest": "3d".repeat(32)
    }}}, "review": "06".repeat(16)});
    let selection = json!({"catalog_index_setup_draft": {"selection": {
        "expected_catalog_revision": 3, "name": "Docs", "primary_root": "/fiction/docs", "data_root": "/fiction/index",
        "collection": "docs", "additional_roots": [], "setup_watch": false
    }}});

    for code in [
        "index_setup_already_registered",
        "catalog_revision_changed",
        "index_setup_storage_occupied",
    ] {
        let (plane, sent, _) = r04_recovery_plane(vec![
            Some(epoch(7)),
            Some(ControlResponse::CatalogIndexSetupDraft {
                draft: draft.clone(),
                request_digest,
                likely_omitted: None,
                untracked_folders: Vec::new(),
            }),
            Some(ControlResponse::Failure { code: code.into() }),
        ]);
        let (cookie, csrf) = private_slot(&plane);
        let (status, reviewed) = envelope(
            &plane,
            api_call(
                &cookie,
                &csrf,
                "catalog.index_setup_draft",
                &selection.to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{reviewed}");
        let (status, refused) = envelope(
            &plane,
            api_call(
                &cookie,
                &csrf,
                "catalog.index_setup_apply",
                &apply.to_string(),
            ),
        )
        .await;
        assert_eq!(status, 409, "{refused}");
        assert_eq!(
            refused,
            json!({
                "schema": "airk-admin/1", "ok": false,
                "error": {"code": code, "class": "refused", "retryable": code == "catalog_revision_changed",
                    "native": {"status": "failure", "code": code}}
            })
        );
        assert_eq!(sent.lock().unwrap().len(), 3);
    }

    let (plane, sent, _) = r04_recovery_plane(vec![
        Some(epoch(7)),
        Some(ControlResponse::CatalogIndexSetupDraft {
            draft,
            request_digest,
            likely_omitted: None,
            untracked_folders: Vec::new(),
        }),
        Some(ControlResponse::CatalogIndexSetupMeasured {
            request_digest,
            size_check: SizeCheck::Fits {
                limits: SourceSize {
                    source_bytes: 9,
                    files: 2,
                },
                measured: SourceSize {
                    source_bytes: 5,
                    files: 1,
                },
            },
            generated_files: None,
        }),
        Some(ControlResponse::CatalogOutcomeUnknown {
            code: "catalog_index_setup_outcome_unknown".into(),
            caller: request.caller,
            key: request.key.clone(),
            request_digest,
            observation: Some(CatalogOutcomeObservation::IndexSetup {
                receipt: Box::new(receipt.clone()),
            }),
        }),
        Some(ControlResponse::CatalogIndexSetupReceipt {
            receipt: Some(receipt),
        }),
    ]);
    let (cookie, csrf) = private_slot(&plane);
    let (status, reviewed) = envelope(
        &plane,
        api_call(
            &cookie,
            &csrf,
            "catalog.index_setup_draft",
            &selection.to_string(),
        ),
    )
    .await;
    assert_eq!(status, 200, "{reviewed}");
    assert_eq!(reviewed["review"], "06".repeat(16));
    assert_eq!(
        reviewed["result"],
        json!({"status": "catalog_index_setup_draft", "request_digest": request_digest,
        "draft": {"schema": 1, "request": public_request, "storage_action": "create_missing_leaf", "review_digest": "3d".repeat(32)}})
    );
    // Measuring names the review and spends nothing of it: the same review is
    // applied below.
    let measure = json!({"method": {"catalog_index_setup_measure": {"draft": reviewed["result"]["draft"]}},
        "review": "06".repeat(16)});
    let (status, measured) = envelope(
        &plane,
        api_call(
            &cookie,
            &csrf,
            "catalog.index_setup_measure",
            &measure.to_string(),
        ),
    )
    .await;
    assert_eq!(status, 200, "{measured}");
    assert_eq!(
        measured["result"],
        json!({"status": "catalog_index_setup_measured", "request_digest": request_digest,
            "size_check": {"state": "fits", "limits": {"source_bytes": 9, "files": 2},
                "measured": {"source_bytes": 5, "files": 1}}})
    );
    let (status, reply) = envelope(
        &plane,
        api_call(
            &cookie,
            &csrf,
            "catalog.index_setup_apply",
            &apply.to_string(),
        ),
    )
    .await;
    assert_eq!(status, 503, "{reply}");
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["class"], "unavailable");
    assert_eq!(reply["error"]["retryable"], false);
    assert!(reply.get("review").is_none());
    assert!(reply.get("request").is_none());
    assert_eq!(
        reply["error"]["native"],
        json!({"status": "catalog_outcome_unknown",
        "code": "catalog_index_setup_outcome_unknown", "request_digest": request_digest,
        "observation": {"kind": "index_setup", "receipt": public_receipt}})
    );
    let lookup = json!({"method": {"catalog_index_setup_receipt": {}}, "review": "06".repeat(16)});
    let (status, saved) = envelope(
        &plane,
        api_call(
            &cookie,
            &csrf,
            "catalog.index_setup_receipt",
            &lookup.to_string(),
        ),
    )
    .await;
    assert_eq!(status, 200, "{saved}");
    assert_eq!(
        saved["result"],
        json!({"status": "catalog_index_setup_receipt", "receipt": public_receipt})
    );
    let sent = sent.lock().unwrap();
    assert_eq!(
        sent.len(),
        5,
        "unknown setup reads its exact receipt; it never replays apply"
    );
    assert_eq!(
        sent[2]["catalog_index_setup_measure"]["draft"],
        sent[3]["catalog_index_setup_apply"]["draft"],
        "the measured draft is the one that is applied"
    );
    assert_eq!(
        sent[3]["catalog_index_setup_apply"]["draft"]["request"]["caller"],
        "c1".repeat(16)
    );
    assert_eq!(
        sent[3]["catalog_index_setup_apply"]["draft"]["request"]["key"],
        json!({"namespace": "0a".repeat(16), "epoch": 7, "nonce": "05".repeat(16)})
    );
    assert_eq!(
        sent[4],
        json!({"catalog_index_setup_receipt": {"caller": "c1".repeat(16),
        "key": {"namespace": "0a".repeat(16), "epoch": 7, "nonce": "05".repeat(16)}}})
    );
}

#[tokio::test]
async fn a_reviewed_move_reaches_the_service_with_the_index_that_it_keeps() {
    use airk_core::catalog_setup::{
        IndexSetupDraft, IndexSetupRequest, SetupMove, SetupSource, SetupStorageAction,
    };
    use airk_core::service::{ProjectRegistration, RequestKey};
    let place = |data: &str| {
        ProjectRegistration::new("/fiction/docs".into(), data.into(), "docs".into()).unwrap()
    };
    let (from, to) = (place("/fiction/index"), place("/fiction/larger"));
    let request = IndexSetupRequest {
        caller: "c1".repeat(16).parse().unwrap(),
        key: RequestKey {
            namespace: "0a".repeat(16).parse().unwrap(),
            epoch: 7,
            nonce: "05".repeat(16).parse().unwrap(),
        },
        expected_catalog_revision: CatalogRevision::try_from(3).unwrap(),
        name: "Docs".into(),
        registration: to.clone(),
        sources: vec![SetupSource {
            canonical_path: "/fiction/docs".into(),
            aliases: vec![],
            owner: true,
        }],
        setup_watch: true,
        exclusions: vec![],
        moves: Some(SetupMove {
            index_id: format!("idx_{}", "0b".repeat(16)).parse().unwrap(),
            from: from.binding,
            definition_revision: CatalogRevision::try_from(4).unwrap(),
            source_revision: CatalogRevision::try_from(6).unwrap(),
        }),
        generated_files: None,
    };
    let request_digest = request.identity().unwrap();
    let draft = IndexSetupDraft::new(
        request,
        SetupStorageAction::CreateMissingLeaf,
        Sha256Digest::from_bytes([0x3d; 32]),
    )
    .unwrap();
    let moves = json!({"index_id": format!("idx_{}", "0b".repeat(16)), "from": from.binding,
        "definition_revision": 4, "source_revision": 6});
    let public_draft = json!({"schema": 1, "storage_action": "create_missing_leaf", "review_digest": "3d".repeat(32),
        "request": {"expected_catalog_revision": 3, "name": "Docs",
            "registration": {"binding": to.binding, "root": "/fiction/docs", "data_root": "/fiction/larger", "collection": "docs"},
            "sources": [{"canonical_path": "/fiction/docs", "aliases": [], "owner": true}], "setup_watch": true, "moves": moves}});
    let (plane, sent, _) = r04_recovery_plane(vec![
        Some(epoch(7)),
        Some(ControlResponse::CatalogIndexSetupDraft {
            draft,
            request_digest,
            likely_omitted: None,
            untracked_folders: Vec::new(),
        }),
        Some(ControlResponse::Failure {
            code: "index_move_busy".into(),
        }),
    ]);
    let (cookie, csrf) = private_slot(&plane);
    let selection = json!({"catalog_index_move_draft": {"selection": {"expected_catalog_revision": 3,
        "index_id": format!("idx_{}", "0b".repeat(16)), "data_root": "/fiction/larger"}}});
    let (status, reviewed) = envelope(
        &plane,
        api_call(
            &cookie,
            &csrf,
            "catalog.index_move_draft",
            &selection.to_string(),
        ),
    )
    .await;
    assert_eq!(status, 200, "{reviewed}");
    assert_eq!(reviewed["result"]["draft"], public_draft);
    let apply = json!({"method": {"catalog_index_setup_apply": {"draft": public_draft}},
        "review": reviewed["review"]});
    let (status, refused) = envelope(
        &plane,
        api_call(
            &cookie,
            &csrf,
            "catalog.index_setup_apply",
            &apply.to_string(),
        ),
    )
    .await;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (409, &json!("index_move_busy")),
        "{refused}"
    );
    let sent = sent.lock().unwrap();
    assert_eq!(sent.len(), 3);
    assert_eq!(
        sent[1]["catalog_index_move_draft"]["selection"]["data_root"],
        "/fiction/larger"
    );
    assert_eq!(
        sent[2]["catalog_index_setup_apply"]["draft"]["request"]["moves"],
        moves
    );
}

#[tokio::test]
async fn r04_observed_cancellation_releases_read_custody_but_pins_uncertain_mutation() {
    let fixture = r04_fixture();
    let mut observations = Vec::new();
    for read in [true, false] {
        let (entered, mut entered_rx) = tokio::sync::mpsc::unbounded_channel();
        let (release, waiting) = tokio::sync::watch::channel(false);
        let calls = Arc::new(AtomicU64::new(0));
        let observed = calls.clone();
        let dispatch: Dispatch = Arc::new(move |method| {
            if matches!(method, ControlMethod::RequestEpoch) {
                return Box::pin(async { Ok(epoch(7)) });
            }
            assert!(if read {
                matches!(method, ControlMethod::CatalogPreview { .. })
            } else {
                matches!(method, ControlMethod::Lifecycle { .. })
            });
            observed.fetch_add(1, Ordering::SeqCst);
            let entered = entered.clone();
            let mut waiting = waiting.clone();
            Box::pin(async move {
                entered.send(()).unwrap();
                waiting.wait_for(|released| *released).await.unwrap();
                Ok(r04_unknown_metadata())
            })
        });
        let sequence = Arc::new(AtomicU8::new(0));
        let plane = Arc::new(AdminPlane::with_sources(
            dispatch,
            Incarnation::from_bytes([1; 16]),
            Arc::new(|| 0),
            Arc::new(move || Some([sequence.fetch_add(1, Ordering::SeqCst) + 1; 32])),
        ));
        let (cookie, csrf) = private_slot(&plane);
        let body = if read {
            fixture["review"]["body"].clone()
        } else {
            r04_prepared_body()
        };
        let request = api_call(
            &cookie,
            &csrf,
            if read { "catalog.preview" } else { PREPARED },
            &body.to_string(),
        );
        let running = plane.clone();
        let task = tokio::spawn(async move { envelope(&running, request).await });
        tokio::time::timeout(std::time::Duration::from_secs(5), entered_rx.recv())
            .await
            .unwrap()
            .unwrap();
        let before = plane.secrets().sessions.review_count(&cookie);
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        release.send(true).unwrap();
        let after = plane.secrets().sessions.review_count(&cookie);
        observations.push((read, before, after, calls.load(Ordering::SeqCst)));
    }
    assert_eq!(
        observations,
        [(true, 1, 0, 1), (false, 1, 1, 1)],
        "only a canceled read proves its reserved mutation identity was unused"
    );
}
