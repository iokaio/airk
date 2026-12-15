// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::admin_plane::ConnectionPeer;
use airk_endpoint::admin_contract::{PeerProof, local::PROJECT_PICKER};
use http::Request;
use http_body_util::{BodyExt, Full};
use serde_json::json;

const PORT: u16 = 41234;
const HOST: &str = "127.0.0.1:41234";
const ORIGIN: &str = "http://127.0.0.1:41234";

#[tokio::test]
async fn locked_bookmark_keeps_copy_recovery_and_exact_csp() -> anyhow::Result<()> {
    let response = locked(PROJECT_PICKER);
    assert_eq!(response.status(), 401);
    let policy = response.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()?
        .to_owned();
    let page = response.into_body().collect().await?.to_bytes();
    let html = std::str::from_utf8(&page)?;
    assert!(html.contains(&format!(
        "id=open-command>airk open --path {PROJECT_PICKER}</code>"
    )));
    assert!(html.contains("role=switch aria-label=\"Dark appearance\""));
    assert!(html.contains("id=copy-status role=status"));
    assert_eq!(html.contains("from the Start menu"), cfg!(windows));
    assert!(html.contains(if cfg!(target_os = "macos") {
        "Press Command+C"
    } else {
        "Press Ctrl+C"
    }));
    let mut expected =
        "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
            .to_owned();
    for (element, directive) in [("style", "style-src"), ("script", "script-src")] {
        let opening = format!("<{element}>");
        let closing = format!("</{element}>");
        let (_, contents) = html.split_once(&opening).unwrap();
        let (source, _) = contents.split_once(&closing).unwrap();
        let digest: [u8; 32] = Sha256::digest(source.as_bytes()).into();
        let encoded = super::super::secrets::secret_text(&digest)
            .replace('-', "+")
            .replace('_', "/");
        expected.push_str(&format!("; {directive} 'sha256-{encoded}='"));
    }
    assert_eq!(policy, expected);
    if std::env::var_os("AIRK_TEST_EMIT_LOCKED_BOOKMARK").is_some() {
        println!("LOCKED_BOOKMARK_CSP {policy}");
        println!("LOCKED_BOOKMARK_HTML {html}");
    }
    Ok(())
}

#[tokio::test]
async fn browser_access_semantics() -> anyhow::Result<()> {
    let plane = AdminPlane::new(
        Arc::new(|_| Box::pin(async { panic!("unexpected dispatch") })),
        airk_core::identity::Incarnation::from_bytes([1; 16]),
    );
    let request =
        |method: &str, target: &str, host: &str, headers: &[(&str, &str)], body: String| {
            let mut builder = Request::builder()
                .method(method)
                .uri(target)
                .header("host", host);
            for (name, value) in headers {
                builder = builder.header(*name, *value);
            }
            builder.body(Full::new(Bytes::from(body))).unwrap()
        };
    let handle = |request| {
        plane.handle(
            request,
            Some(ConnectionPeer::proven(PeerProof::SameUser)),
            PORT,
            false,
        )
    };
    let bearer = format!("Bearer {TEST_SECRET}");
    let auth = [("authorization", bearer.as_str())];
    let missing = handle(request("GET", PROJECT_PICKER, HOST, &[], String::new())).await;
    assert_eq!(missing.status(), 401);
    let mut cases = vec![json!(["missing_credential", missing.status().as_u16()])];
    let locked_html = missing.into_body().collect().await?.to_bytes();
    assert!(
        std::str::from_utf8(&locked_html)?.contains(&format!("airk open --path {PROJECT_PICKER}"))
    );

    let body = json!({"target":PROJECT_PICKER}).to_string();
    let response = handle(request(
        "POST",
        http_access::LAUNCH_PATH,
        HOST,
        &[
            auth[0],
            ("origin", ORIGIN),
            ("content-type", "application/json"),
        ],
        body.clone(),
    ))
    .await;
    assert_eq!(response.status(), 400);
    cases.push(json!([
        "missing_request_header",
        response.status().as_u16()
    ]));
    let post_headers = [
        auth[0],
        ("origin", ORIGIN),
        ("content-type", "application/json"),
        ("x-airk-request", "1"),
    ];
    let mut headers = post_headers.to_vec();
    headers.push(("sec-fetch-site", "none"));
    let refused = handle(request(
        "POST",
        http_access::LAUNCH_PATH,
        HOST,
        &headers,
        body.clone(),
    ))
    .await;
    assert_eq!(refused.status(), 403);
    cases.push(json!(["api_fetch_site_none", refused.status().as_u16()]));
    let response = handle(request(
        "POST",
        http_access::LAUNCH_PATH,
        HOST,
        &post_headers,
        body,
    ))
    .await;
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let reply: LaunchReply =
        serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
    assert_ne!(reply.proof, TEST_SECRET);
    let enter = format!("/admin/enter?l={}", reply.proof);
    let response = handle(request(
        "GET",
        &enter,
        HOST,
        &[("sec-fetch-site", "none")],
        String::new(),
    ))
    .await;
    assert_eq!(response.status(), 303);
    cases.push(json!([
        "launch_exchange",
        response.status().as_u16(),
        response.headers()[header::LOCATION].to_str()?
    ]));
    assert_eq!(response.headers()[header::LOCATION], PROJECT_PICKER);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
    let set_cookie = response.headers()[header::SET_COOKIE].to_str()?;
    let (cookie, attributes) = set_cookie.split_once("; ").unwrap();
    assert_eq!(
        attributes,
        "HttpOnly; SameSite=Strict; Path=/admin; Max-Age=34560000"
    );
    assert!(!cookie.contains(TEST_SECRET));
    let cookie = [("cookie", cookie)];
    let wrong = [("authorization", "Bearer wrong")];
    let cross = [cookie[0], ("sec-fetch-site", "cross-site")];
    let foreign = [cookie[0], ("origin", "http://elsewhere.invalid")];
    for (name, target, host, headers, status) in [
        ("valid_bearer", PROJECT_PICKER, HOST, auth.as_slice(), 200),
        ("valid_cookie", PROJECT_PICKER, HOST, cookie.as_slice(), 200),
        ("wrong_token", PROJECT_PICKER, HOST, wrong.as_slice(), 401),
        ("cross_site", PROJECT_PICKER, HOST, cross.as_slice(), 403),
        ("bad_origin", PROJECT_PICKER, HOST, foreign.as_slice(), 403),
        (
            "bad_host",
            PROJECT_PICKER,
            "elsewhere.invalid",
            cookie.as_slice(),
            403,
        ),
        ("reused_launch_proof", enter.as_str(), HOST, &[], 401),
        (
            "forged_launch_proof",
            "/admin/enter?l=forged",
            HOST,
            &[],
            401,
        ),
    ] {
        let response = handle(request("GET", target, host, headers, String::new())).await;
        assert_eq!(response.status(), status);
        cases.push(json!([name, response.status().as_u16()]));
        assert!(!response.headers().contains_key(header::SET_COOKIE));
    }
    let emitted = json!({"schema":"airk.i3.access-cases/1", "cases":cases});
    let pinned: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/split/i3/browser_access_cases.json"
    ))?;
    assert_eq!(emitted, pinned);
    println!("{emitted}");
    let mut rotated = HeaderMap::new();
    rotated.insert(header::COOKIE, HeaderValue::from_str(cookie[0].1)?);
    assert_eq!(
        credential(&rotated, &"d".repeat(64)),
        Err(AdminCode::AdminSessionInvalid)
    );
    Ok(())
}

#[tokio::test]
async fn browser_logout_expires_only_the_admitted_cookie() -> anyhow::Result<()> {
    const LOGOUT: &str = "/admin/api/v1/session/logout";
    let plane = AdminPlane::new(
        Arc::new(|_| Box::pin(async { panic!("logout must not dispatch") })),
        airk_core::identity::Incarnation::from_bytes([1; 16]),
    );
    let cookie = format!("{COOKIE_NAME}={}", derived_cookie(TEST_SECRET));
    let bearer = format!("Bearer {TEST_SECRET}");
    let send = |method: &str,
                target: &str,
                origin: &str,
                credential: Option<(&str, &str)>,
                request_header: bool,
                fetch_site: &str,
                proof: PeerProof,
                body: &'static str| {
        let mut request = Request::builder()
            .method(method)
            .uri(target)
            .header(header::HOST, HOST);
        if method == "POST" {
            request = request
                .header(header::ORIGIN, origin)
                .header(header::CONTENT_TYPE, "application/json")
                .header("sec-fetch-site", fetch_site);
        }
        if request_header {
            request = request.header("x-airk-request", "1");
        }
        if let Some((name, value)) = credential {
            request = request.header(name, value);
        }
        plane.handle(
            request
                .body(Full::new(Bytes::from_static(body.as_bytes())))
                .unwrap(),
            Some(ConnectionPeer::proven(proof)),
            PORT,
            false,
        )
    };
    let valid = Some(("cookie", cookie.as_str()));
    for (target, origin, credential, request_header, fetch_site, proof, body, status) in [
        (
            LOGOUT,
            "http://foreign.invalid",
            valid,
            true,
            "same-origin",
            PeerProof::SameUser,
            "",
            403,
        ),
        (
            LOGOUT,
            ORIGIN,
            valid,
            false,
            "same-origin",
            PeerProof::SameUser,
            "",
            400,
        ),
        (
            LOGOUT,
            ORIGIN,
            None,
            true,
            "same-origin",
            PeerProof::SameUser,
            "",
            401,
        ),
        (
            LOGOUT,
            ORIGIN,
            Some(("authorization", bearer.as_str())),
            true,
            "same-origin",
            PeerProof::SameUser,
            "",
            401,
        ),
        (
            LOGOUT,
            ORIGIN,
            valid,
            true,
            "same-site",
            PeerProof::SameUser,
            "",
            403,
        ),
        (
            LOGOUT,
            ORIGIN,
            valid,
            true,
            "same-origin",
            PeerProof::OtherUser,
            "",
            403,
        ),
        (
            LOGOUT,
            ORIGIN,
            valid,
            true,
            "same-origin",
            PeerProof::SameUser,
            "{}",
            413,
        ),
        (
            "/admin/api/v1/session/logout?next=help",
            ORIGIN,
            valid,
            true,
            "same-origin",
            PeerProof::SameUser,
            "",
            404,
        ),
    ] {
        let response = send(
            "POST",
            target,
            origin,
            credential,
            request_header,
            fetch_site,
            proof,
            body,
        )
        .await;
        assert_eq!(response.status().as_u16(), status);
        assert!(!response.headers().contains_key(header::SET_COOKIE));
    }
    // Repeating the same admitted request returns the same expiry. It cannot
    // revoke the cookie held by another browser or rotate the Bearer token.
    for _ in 0..2 {
        let reply = send(
            "POST",
            LOGOUT,
            ORIGIN,
            valid,
            true,
            "same-origin",
            PeerProof::SameUser,
            "",
        )
        .await;
        assert_eq!(reply.status(), 204);
        assert_eq!(
            reply.headers().get_all(header::SET_COOKIE).iter().count(),
            1
        );
        assert_eq!(
            reply.headers()[header::SET_COOKIE],
            format!("{COOKIE_NAME}=; HttpOnly; SameSite=Strict; Path=/admin; Max-Age=0")
        );
        assert_eq!(reply.headers()[header::CACHE_CONTROL], "no-store");
        assert!(reply.into_body().collect().await?.to_bytes().is_empty());
    }
    let reply = send(
        "GET",
        "/admin",
        "",
        None,
        false,
        "",
        PeerProof::SameUser,
        "",
    )
    .await;
    assert_eq!(reply.status(), 401);
    assert!(
        std::str::from_utf8(&reply.into_body().collect().await?.to_bytes())?.contains("airk open")
    );
    for credential in [valid, Some(("authorization", bearer.as_str()))] {
        let reply = send(
            "GET",
            PROJECT_PICKER,
            "",
            credential,
            false,
            "",
            PeerProof::SameUser,
            "",
        )
        .await;
        assert_eq!(reply.status(), 200);
    }
    Ok(())
}

#[tokio::test]
async fn local_records_bookmark_accepts_only_a_project_and_expiring_single_use_proof()
-> anyhow::Result<()> {
    const TARGET: &str = "/admin/spaces/prj_11111111111111111111111111111111/workbench/records";
    let access = BrowserAccess::default();
    for bad in [
        "/admin/spaces/service/workbench/records",
        "/admin/spaces/prj_invalid/workbench/records",
        "https://elsewhere.invalid/admin/spaces/prj_11111111111111111111111111111111/workbench/records",
    ] {
        let response = access
            .launch(
                Full::new(Bytes::from(json!({"target":bad}).to_string())),
                TEST_SECRET,
            )
            .await;
        assert_eq!(response.status(), 400);
    }
    let response = access
        .launch(
            Full::new(Bytes::from(json!({"target":TARGET}).to_string())),
            TEST_SECRET,
        )
        .await;
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let reply: LaunchReply =
        serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
    let now = Instant::now();
    let redeemed = access
        .redeem(&reply.proof, TEST_SECRET, now)
        .map_err(|_| anyhow::anyhow!("valid Local records launch refused"))?;
    assert_eq!(redeemed.target, TARGET);
    assert!(matches!(
        access.redeem(&reply.proof, TEST_SECRET, now),
        Err(AdminCode::AdminSessionInvalid)
    ));
    let expiring = access
        .issue(TARGET.into(), TEST_SECRET, now)
        .map_err(|_| anyhow::anyhow!("Local records launch unavailable"))?;
    assert!(matches!(
        access.redeem(&expiring, TEST_SECRET, now + LAUNCH_AGE),
        Err(AdminCode::AdminSessionInvalid)
    ));
    Ok(())
}

#[test]
fn launch_expiry_rotation_and_restart_consume_or_refuse_proofs() {
    let service = BrowserAccess::default();
    let now = Instant::now();
    let expired = service
        .issue(PROJECT_PICKER.into(), TEST_SECRET, now)
        .unwrap();
    let refusal = service
        .redeem(&expired, TEST_SECRET, now + LAUNCH_AGE)
        .err();
    assert_eq!(refusal, Some(AdminCode::AdminSessionInvalid));
    println!("{}", json!({"expired_launch_proof":refusal}));
    let forged = "f".repeat(64);
    assert!(matches!(
        service.redeem(&forged, TEST_SECRET, now),
        Err(AdminCode::AdminSessionInvalid)
    ));
    let issued = service
        .issue(PROJECT_PICKER.into(), TEST_SECRET, now)
        .unwrap();
    assert!(
        service
            .pending
            .lock()
            .unwrap()
            .contains_key(&<[u8; 32]>::from(Sha256::digest(issued.as_bytes())))
    );
    let restarted = BrowserAccess::default();
    assert!(matches!(
        restarted.redeem(&issued, TEST_SECRET, now),
        Err(AdminCode::AdminSessionInvalid)
    ));
    assert!(matches!(
        service.redeem(&issued, &"b".repeat(64), now),
        Err(AdminCode::AdminSessionInvalid)
    ));
    assert!(matches!(
        service.redeem(&issued, TEST_SECRET, now),
        Err(AdminCode::AdminSessionInvalid)
    ));
}
