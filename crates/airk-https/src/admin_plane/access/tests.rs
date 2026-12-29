// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::admin_plane::{ConnectionPeer, system_clock};
use airk_endpoint::admin_contract::PeerProof;
use http::Request;
use http_body_util::{BodyExt, Full};
use serde_json::json;

const PORT: u16 = 41234;
const HOST: &str = "127.0.0.1:41234";
const ORIGIN: &str = "http://127.0.0.1:41234";
const FOLDERS: &str = "/admin/manage/folders";

#[tokio::test]
async fn locked_bookmark_keeps_copy_recovery_and_exact_csp() -> anyhow::Result<()> {
    let response = locked(Page::Folders);
    assert_eq!(response.status(), 401);
    let policy = response.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()?
        .to_owned();
    let page = response.into_body().collect().await?.to_bytes();
    let html = std::str::from_utf8(&page)?;
    assert!(html.contains("id=open-command>airk open admin</code>"));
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
    Ok(())
}

/// Every page names the command that opens it again.
#[tokio::test]
async fn a_locked_page_names_its_own_open_command() -> anyhow::Result<()> {
    for (page, command) in [
        (Page::Landing, "airk open"),
        (Page::Workbench, "airk open workbench"),
        (Page::Folders, "airk open admin"),
        (Page::Groups, "airk open admin"),
        (Page::Agents, "airk open admin"),
        (Page::Usage, "airk open admin"),
        (Page::Diagnostics, "airk open diagnostics"),
        (Page::Help, "airk open help"),
    ] {
        let body = locked(page).into_body().collect().await?.to_bytes();
        let html = std::str::from_utf8(&body)?;
        assert!(html.contains(&format!("id=open-command>{command}</code>")));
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
    let missing = handle(request("GET", FOLDERS, HOST, &[], String::new())).await;
    assert_eq!(missing.status(), 401);
    let mut cases = vec![json!(["missing_credential", missing.status().as_u16()])];
    let locked_html = missing.into_body().collect().await?.to_bytes();
    assert!(std::str::from_utf8(&locked_html)?.contains(">airk open admin<"));

    let body = json!({"target":FOLDERS}).to_string();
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
    assert_eq!(response.headers()[header::LOCATION], FOLDERS);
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
        ("valid_bearer", FOLDERS, HOST, auth.as_slice(), 200),
        ("valid_cookie", FOLDERS, HOST, cookie.as_slice(), 200),
        ("wrong_token", FOLDERS, HOST, wrong.as_slice(), 401),
        ("cross_site", FOLDERS, HOST, cross.as_slice(), 403),
        ("bad_origin", FOLDERS, HOST, foreign.as_slice(), 403),
        (
            "bad_host",
            FOLDERS,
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
    let mut rotated = HeaderMap::new();
    rotated.insert(header::COOKIE, HeaderValue::from_str(cookie[0].1)?);
    let replaced = Access {
        token: "d".repeat(64),
        browser_sessions: 0,
    };
    assert_eq!(
        credential(&rotated, &replaced, system_clock()),
        Err(AdminCode::AdminSessionInvalid)
    );
    Ok(())
}

#[tokio::test]
async fn a_sign_out_ends_its_cookie_and_leaves_the_bearer() -> anyhow::Result<()> {
    const LOGOUT: &str = "/admin/api/v1/session/logout";
    let plane = AdminPlane::new(
        Arc::new(|_| Box::pin(async { panic!("logout must not dispatch") })),
        airk_core::identity::Incarnation::from_bytes([1; 16]),
    );
    let cookie = test_cookie(system_clock());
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
    let again = send(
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
    assert_eq!(again.status(), 401);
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
    for (credential, status) in [
        (valid, 401),
        (Some(("authorization", bearer.as_str())), 200),
    ] {
        let reply = send(
            "GET",
            FOLDERS,
            "",
            credential,
            false,
            "",
            PeerProof::SameUser,
            "",
        )
        .await;
        assert_eq!(reply.status(), status);
    }
    Ok(())
}

/// One installation on disk with a given clock. Each plane is one run of the
/// service.
struct Installation {
    root: tempfile::TempDir,
    endpoint: EndpointDescriptor,
    now: Arc<AtomicU64>,
}

impl Installation {
    fn new() -> anyhow::Result<Self> {
        let root = tempfile::tempdir()?;
        crate::local_ipc::prepare_root(&root.path().join("http-1"))?;
        let endpoint = EndpointDescriptor {
            schema: airk_core::service_http::HTTP_CONTRACT_VERSION,
            installation: airk_core::identity::Sha256Digest::from_bytes([1; 32]),
            user: crate::local_ipc::current_user()?,
            namespace: airk_core::identity::Incarnation::from_bytes([2; 16]),
            generation: 1,
            service_instance: airk_core::identity::Incarnation::from_bytes([3; 16]),
            executable_sha256: airk_core::identity::Sha256Digest::from_bytes([4; 32]),
            url: airk_core::service_http::LoopbackMcpUrl::new(PORT)?,
            state: airk_core::service_http::EndpointState::Ready,
            predecessor_digest: None,
        };
        http_access::initialize(root.path(), &endpoint)?;
        Ok(Self {
            root,
            endpoint,
            now: Arc::new(AtomicU64::new(1_800_000_000_000)),
        })
    }

    fn start(&self) -> AdminPlane {
        let now = self.now.clone();
        AdminPlane::with_sources(
            Arc::new(|_| Box::pin(async { panic!("a session never dispatches") })),
            airk_core::identity::Incarnation::from_bytes([1; 16]),
            Arc::new(move || now.load(Ordering::SeqCst)),
            super::super::system_random(),
        )
        .with_browser_access(self.root.path().to_owned(), self.endpoint.clone())
    }

    fn record(&self) -> Access {
        http_access::load_access(self.root.path(), &self.endpoint).unwrap()
    }

    /// `airk open`, and the browser that follows it.
    async fn sign_in(&self, plane: &AdminPlane) -> String {
        self.now.fetch_add(1, Ordering::SeqCst);
        let entered = self.enter(plane).await;
        assert_eq!(entered.status(), 303);
        cookie_of(&entered).unwrap()
    }

    async fn enter(&self, plane: &AdminPlane) -> HttpResponse {
        let body = Full::new(Bytes::from(json!({ "target": FOLDERS }).to_string()));
        let reply = plane
            .browser_access
            .launch(body, &self.record().token)
            .await;
        let reply = reply.into_body().collect().await.unwrap().to_bytes();
        let LaunchReply { proof } = serde_json::from_slice(&reply).unwrap();
        let entered = plane.handle(
            Request::get(format!("/admin/enter?l={proof}"))
                .header("host", HOST)
                .body(Full::new(Bytes::new()))
                .unwrap(),
            Some(ConnectionPeer::proven(PeerProof::SameUser)),
            PORT,
            false,
        );
        entered.await
    }
}

fn cookie_of(entered: &HttpResponse) -> Option<String> {
    let cookie = entered.headers().get(header::SET_COOKIE)?.to_str().ok()?;
    Some(cookie.split_once(';')?.0.to_owned())
}

async fn send(
    plane: &AdminPlane,
    method: &str,
    path: &str,
    credential: Option<(&str, &str)>,
) -> (u16, HeaderMap, Bytes) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("host", HOST);
    if method == "POST" {
        request = request
            .header("origin", ORIGIN)
            .header("content-type", "application/json")
            .header("x-airk-request", "1");
    }
    if let Some((name, value)) = credential {
        request = request.header(name, value);
    }
    let reply = plane
        .handle(
            request.body(Full::new(Bytes::new())).unwrap(),
            Some(ConnectionPeer::proven(PeerProof::SameUser)),
            PORT,
            false,
        )
        .await;
    let (parts, body) = reply.into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    (parts.status.as_u16(), parts.headers, body)
}

async fn opens(plane: &AdminPlane, cookie: &str) -> bool {
    let (status, _, _) = send(plane, "GET", FOLDERS, Some(("cookie", cookie))).await;
    assert!(matches!(status, 200 | 401), "{status}");
    status == 200
}

async fn sign_out(plane: &AdminPlane, cookie: Option<&str>) -> (u16, HeaderMap, Bytes) {
    let credential = cookie.map(|cookie| ("cookie", cookie));
    send(plane, "POST", "/admin/api/v1/session/logout", credential).await
}

#[tokio::test]
async fn a_sign_out_ends_the_cookies_of_every_browser_also_after_a_restart() -> anyhow::Result<()> {
    let installation = Installation::new()?;
    let service = installation.start();
    let first = installation.sign_in(&service).await;
    let second = installation.sign_in(&service).await;
    assert_ne!(first, second);
    assert!(opens(&service, &first).await && opens(&service, &second).await);

    // A session that is still valid survives a restart.
    let service = installation.start();
    assert!(opens(&service, &first).await && opens(&service, &second).await);

    let token = installation.record().token;
    let (status, headers, _) = sign_out(&service, Some(&first)).await;
    assert_eq!(status, 204);
    assert!(
        headers[header::SET_COOKIE]
            .to_str()?
            .starts_with("airk_local=;")
    );
    for service in [&service, &installation.start()] {
        assert!(!opens(service, &first).await && !opens(service, &second).await);
        // A program goes on with the token that it has.
        let bearer = format!("Bearer {token}");
        let program = send(service, "GET", FOLDERS, Some(("authorization", &bearer))).await;
        assert_eq!(program.0, 200);
    }
    assert!(installation.record().token == token);
    let next = installation.sign_in(&service).await;
    assert!(opens(&service, &next).await && opens(&installation.start(), &next).await);
    Ok(())
}

#[tokio::test]
async fn two_sign_outs_at_once_are_both_saved() -> anyhow::Result<()> {
    let installation = Installation::new()?;
    let service = installation.start();
    let first = installation.sign_in(&service).await;
    let second = installation.sign_in(&service).await;
    let third = installation.sign_in(&service).await;
    let watch = |cookie: &str| {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_str(cookie).unwrap());
        let now = installation.now.load(Ordering::SeqCst);
        let Ok(Credential::Cookie(cookie)) = credential(&headers, &installation.record(), now)
        else {
            panic!("an admitted cookie");
        };
        service.browser_access.watch(cookie, &service.clock)
    };
    // Both were admitted before either one took effect.
    let (one, two) = (watch(&first), watch(&second));
    let access = &service.browser_access;
    let empty = || Full::new(Bytes::new());
    let (one, two) = tokio::join!(
        access.logout(empty(), Some(&one)),
        access.logout(empty(), Some(&two))
    );
    assert_eq!((one.status().as_u16(), two.status().as_u16()), (204, 204));
    assert_eq!(installation.record().browser_sessions, 2);
    assert!(!opens(&service, &third).await && !opens(&installation.start(), &third).await);
    Ok(())
}

/// A full disk must not keep a person signed in, and the reply must not say
/// that everything is done.
#[tokio::test]
async fn a_sign_out_that_cannot_be_saved_still_ends_every_session_and_says_so() -> anyhow::Result<()>
{
    let installation = Installation::new()?;
    let service = installation.start();
    let first = installation.sign_in(&service).await;
    let second = installation.sign_in(&service).await;
    // Nothing can take the writer's lock while a directory has its name.
    let lock = installation.root.path().join("http-1/access-token.lock");
    std::fs::create_dir(&lock)?;

    // The second time, this browser has no cookie to say it with.
    for cookie in [Some(first.as_str()), None] {
        let (status, headers, body) = sign_out(&service, cookie).await;
        assert_eq!(status, 200);
        assert!(
            headers[header::SET_COOKIE]
                .to_str()?
                .starts_with("airk_local=;")
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body)?,
            json!({"schema": "airk-admin/1", "ok": true, "operation": "session.logout", "result": {"saved": false}})
        );
        assert!(!opens(&service, &first).await && !opens(&service, &second).await);
    }
    // This is what the reply warns about.
    assert!(opens(&installation.start(), &second).await);

    std::fs::remove_dir(&lock)?;
    assert_eq!(sign_out(&service, None).await.0, 204);
    assert!(!opens(&installation.start(), &second).await);
    // Nothing is left to save, so a stranger gets the ordinary refusal.
    assert_eq!(sign_out(&service, None).await.0, 401);
    Ok(())
}

/// A cookie with a number that was never saved would open again when a later
/// sign-out reaches that number.
#[tokio::test]
async fn nobody_enters_before_the_last_sign_out_is_saved() -> anyhow::Result<()> {
    let installation = Installation::new()?;
    let service = installation.start();
    let first = installation.sign_in(&service).await;
    let mut issued = vec![first.clone()];
    let lock = installation.root.path().join("http-1/access-token.lock");
    std::fs::create_dir(&lock)?;
    assert_eq!(sign_out(&service, Some(&first)).await.0, 200);

    installation.now.fetch_add(1, Ordering::SeqCst);
    let refused = installation.enter(&service).await;
    issued.extend(cookie_of(&refused));
    let status = refused.status();
    let page = refused.into_body().collect().await?.to_bytes();
    let page = std::str::from_utf8(&page)?;

    // The service starts again and knows only the saved number. The next
    // sign-out that is saved reaches the number of the one that was not.
    let restarted = installation.start();
    let next = installation.sign_in(&restarted).await;
    issued.push(next.clone());
    std::fs::remove_dir(&lock)?;
    assert_eq!(sign_out(&restarted, Some(&next)).await.0, 204);
    assert_eq!(installation.record().browser_sessions, 1);
    for cookie in &issued {
        assert!(
            !opens(&restarted, cookie).await,
            "a signed-out browser is back"
        );
    }
    assert_eq!(status, 503);
    assert!(
        page.contains("has free space, then open AIRK again."),
        "{page}"
    );

    // Entering repeats the save itself, and takes the number after it.
    std::fs::remove_file(&lock)?;
    std::fs::create_dir(&lock)?;
    let own = installation.sign_in(&restarted).await;
    assert_eq!(sign_out(&restarted, Some(&own)).await.0, 200);
    std::fs::remove_dir(&lock)?;
    let entered = installation.sign_in(&restarted).await;
    assert_eq!(installation.record().browser_sessions, 2);
    assert!(opens(&installation.start(), &entered).await);
    Ok(())
}

/// The highest number cannot be raised, so no sign-out ever says that it is
/// done with it.
#[tokio::test]
async fn a_number_that_cannot_rise_never_answers_that_a_sign_out_is_saved() -> anyhow::Result<()> {
    let installation = Installation::new()?;
    http_access::end_browser_sessions(
        installation.root.path(),
        &installation.endpoint,
        u64::MAX - 1,
    )
    .map_err(anyhow::Error::from)?;
    let service = installation.start();
    let cookie = installation.sign_in(&service).await;
    let (status, _, body) = sign_out(&service, Some(&cookie)).await;
    assert_eq!(status, 200);
    assert!(std::str::from_utf8(&body)?.contains("\"saved\":false"));
    assert!(!opens(&service, &cookie).await);
    installation.now.fetch_add(1, Ordering::SeqCst);
    assert_eq!(installation.enter(&service).await.status(), 503);

    // A record that has it is damaged, like one with any other invalid member.
    let path = installation.root.path().join("http-1/access-token.json");
    let written = std::fs::read_to_string(&path)?;
    let highest = written.replace(&(u64::MAX - 1).to_string(), &u64::MAX.to_string());
    assert_ne!(highest, written);
    std::fs::write(&path, highest)?;
    let service = installation.start();
    assert_ne!(sign_out(&service, Some(&cookie)).await.0, 204);
    Ok(())
}

/// The clock can be set back. A session still names one browser, so another one
/// never takes its opening.
#[tokio::test]
async fn a_clock_that_goes_back_gives_out_no_session_twice() -> anyhow::Result<()> {
    const A: u64 = 1_800_000_000_000;
    let access = BrowserAccess::default();
    let now = Arc::new(AtomicU64::new(A));
    let told = now.clone();
    let clock: Clock = Arc::new(move || told.load(Ordering::SeqCst));
    let enter = async |time: u64| -> anyhow::Result<(HttpResponse, String)> {
        now.store(time, Ordering::SeqCst);
        let launch = json!({"target": "/admin/workbench", "opening": opening("payout")});
        let launch = proof(&access, launch)
            .await
            .map_err(|status| anyhow::anyhow!("{status}"))?;
        let uri = format!("/admin/enter?l={launch}").parse::<Uri>()?;
        let entered = access.enter(&uri, &clock).await;
        let location = entered.headers().get(header::LOCATION);
        let name = location.and_then(|at| at.to_str().ok()?.strip_prefix("/admin/workbench#open="));
        let name = name.unwrap_or_default().to_owned();
        Ok((entered, name))
    };
    let (own, opening) = enter(A).await?;
    let (second, _) = enter(A + 7).await?;
    let (third, _) = enter(A).await?;
    assert_eq!(
        (own.status().as_u16(), second.status().as_u16()),
        (303, 303)
    );
    assert!(
        third.headers().get(header::SET_COOKIE).is_none(),
        "the time of the first session"
    );
    // Once the clock has passed the last session, the next one is its own.
    let (fourth, _) = enter(A + 8).await?;
    assert_eq!(fourth.status(), 303);

    let watch = |entered: &HttpResponse| {
        let mut headers = HeaderMap::new();
        let cookie = cookie_of(entered).unwrap();
        headers.insert(header::COOKIE, HeaderValue::from_str(&cookie).unwrap());
        let record = Access {
            token: TEST_SECRET.into(),
            browser_sessions: 0,
        };
        let Ok(Credential::Cookie(cookie)) = credential(&headers, &record, A + 8) else {
            panic!("an admitted cookie");
        };
        access.watch(cookie, &clock)
    };
    // Every other session gets nothing and leaves the opening to its own.
    for other in [&second, &fourth] {
        assert_eq!(access.take_opening(&opening, &watch(other)).unwrap(), None);
    }
    assert!(
        access
            .take_opening(&opening, &watch(&own))
            .unwrap()
            .is_some()
    );
    Ok(())
}

#[tokio::test]
async fn a_session_ends_400_days_after_its_start_and_never_starts_in_the_future()
-> anyhow::Result<()> {
    const DAY_MS: u64 = 24 * 60 * 60 * 1000;
    let installation = Installation::new()?;
    let service = installation.start();
    let cookie = installation.sign_in(&service).await;
    let start = installation.now.load(Ordering::SeqCst);
    for (now, open) in [
        (start, true),
        (start + 400 * DAY_MS - 1, true),
        (start + 400 * DAY_MS, false),
        (start - 1, false),
    ] {
        installation.now.store(now, Ordering::SeqCst);
        assert_eq!(opens(&service, &cookie).await, open, "{now}");
        assert_eq!(opens(&installation.start(), &cookie).await, open, "{now}");
    }
    // Another spelling or another time is another cookie.
    installation.now.store(start, Ordering::SeqCst);
    let mac = cookie.split_once('.').unwrap().1;
    for forged in [
        format!("airk_local=0{start}.{mac}"),
        format!("airk_local=+{start}.{mac}"),
        format!("airk_local={}.{mac}", start - 1),
        format!("airk_local={mac}"),
        format!("airk_local={start}."),
        "airk_local=".to_owned(),
    ] {
        assert!(!opens(&service, &forged).await, "{forged}");
    }
    Ok(())
}

fn session_at(now_ms: u64) -> Cookie {
    let access = Access {
        token: TEST_SECRET.into(),
        browser_sessions: 0,
    };
    Cookie::issue(&access, now_ms)
}

fn opening(query: &str) -> serde_json::Value {
    json!({
        "base": {"kind": "named", "name": "group:Payouts"},
        "locations": {"include": [{"mode": "subtree", "at": {"folder": "Payments", "path": "src"}}]},
        "search": {"query": query}
    })
}

async fn proof(access: &BrowserAccess, body: serde_json::Value) -> Result<String, u16> {
    let response = access
        .launch(Full::new(Bytes::from(body.to_string())), TEST_SECRET)
        .await;
    if response.status() != 200 {
        return Err(response.status().as_u16());
    }
    let body = response.into_body().collect().await.unwrap().to_bytes();
    Ok(serde_json::from_slice::<LaunchReply>(&body).unwrap().proof)
}

/// The browser's own entry request, each with a fresh link. Only a proven
/// same-account peer at this address gets the redirect and the cookie.
#[tokio::test]
async fn an_entry_needs_this_address_and_a_proven_same_account_peer() -> anyhow::Result<()> {
    let plane = AdminPlane::new(
        Arc::new(|_| Box::pin(async { panic!("an entry never dispatches") })),
        airk_core::identity::Incarnation::from_bytes([1; 16]),
    );
    let elsewhere = Some("http://elsewhere.invalid");
    for (host, origin, peer, refused) in [
        (HOST, None, PeerProof::SameUser, None),
        (
            HOST,
            None,
            PeerProof::Unavailable,
            Some("admin_peer_refused"),
        ),
        (HOST, None, PeerProof::OtherUser, Some("admin_peer_refused")),
        (
            "elsewhere.invalid",
            None,
            PeerProof::SameUser,
            Some("admin_host_refused"),
        ),
        (
            HOST,
            elsewhere,
            PeerProof::SameUser,
            Some("admin_origin_refused"),
        ),
    ] {
        let link = proof(&plane.browser_access, json!({"target": FOLDERS}))
            .await
            .map_err(|status| anyhow::anyhow!("launch {status}"))?;
        let mut request =
            Request::get(format!("{}?l={link}", http_access::ENTER_PATH)).header("host", host);
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        let entered = plane
            .handle(
                request.body(Full::new(Bytes::new()))?,
                Some(ConnectionPeer::proven(peer)),
                PORT,
                false,
            )
            .await;
        let (parts, body) = entered.into_parts();
        let body = body.collect().await?.to_bytes();
        if let Some(code) = refused {
            assert_eq!(parts.status, 403, "{code}");
            assert!(!parts.headers.contains_key(header::SET_COOKIE), "{code}");
            let body: serde_json::Value = serde_json::from_slice(&body)?;
            assert_eq!(body["error"]["code"], code);
        } else {
            assert_eq!(parts.status, 303);
            assert_eq!(parts.headers[header::LOCATION], FOLDERS);
            assert!(parts.headers.contains_key(header::SET_COOKIE));
        }
    }
    Ok(())
}

/// A launch names a page of this build and nothing else. Only the Workbench
/// takes a search.
#[tokio::test]
async fn a_launch_names_one_page_and_only_the_workbench_takes_an_opening() {
    let access = BrowserAccess::default();
    for target in [
        "/admin/",
        "/admin/workbench",
        FOLDERS,
        "/admin/manage/diagnostics",
        "/admin/help",
        "/admin/help/getting-started",
    ] {
        assert!(proof(&access, json!({"target": target})).await.is_ok());
    }
    for refused in [
        json!({"target": "/admin/spaces/service/manage/records"}),
        json!({"target": "/admin/workbench?query=x"}),
        json!({"target": "/admin/workbench#open=x"}),
        json!({"target": "/admin/assets/app.a.js"}),
        json!({"target": "https://elsewhere.invalid/admin/workbench"}),
        json!({"target": "//elsewhere.invalid/admin/workbench"}),
        json!({"target": FOLDERS, "opening": opening("payout")}),
        // Locations narrow a base, so they need one.
        json!({"target": "/admin/workbench", "opening": {
            "base": null, "locations": {"include": [{"mode": "subtree", "at": {"path": "src"}}]}, "search": null}}),
        json!({"target": "/admin/workbench", "opening": opening("")}),
        json!({"target": "/admin/workbench", "opening": {"base": null, "search": null, "reader": "owner"}}),
        json!({"target": "/admin/workbench", "caller": "owner"}),
    ] {
        assert_eq!(proof(&access, refused.clone()).await, Err(400), "{refused}");
    }
}

/// The scope and the query travel through the service. The address holds a
/// name that works once.
#[tokio::test]
async fn an_opening_is_handed_over_once_and_never_in_the_address() -> anyhow::Result<()> {
    let access = BrowserAccess::default();
    let query = "a private search text";
    let launch = proof(
        &access,
        json!({"target": "/admin/workbench", "opening": opening(query)}),
    )
    .await
    .unwrap();
    let clock: Clock = Arc::new(|| 1_800_000_000_000);
    let entered = access
        .enter(&format!("/admin/enter?l={launch}").parse::<Uri>()?, &clock)
        .await;
    assert_eq!(entered.status(), 303);
    let location = entered.headers()[header::LOCATION].to_str()?.to_owned();
    let name = location.strip_prefix("/admin/workbench#open=").unwrap();
    assert!(name.len() == 32 && name.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert!(!location.contains("private") && !location.contains("Payouts"));
    let session = |now| access.watch(session_at(now), &clock);
    let (own, other) = (session(1_800_000_000_000), session(1_799_999_999_999));
    // Another browser of this account finds nothing, and uses nothing up.
    assert_eq!(access.take_opening(name, &other).unwrap(), None);
    let taken = access.take_opening(name, &own).unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(&taken)?["base"],
        json!({"kind": "named", "name": "group:Payouts"})
    );
    assert_eq!(taken.search.unwrap().query, query);
    assert_eq!(access.take_opening(name, &own).unwrap(), None);
    assert_eq!(access.take_opening(&"0".repeat(32), &own).unwrap(), None);
    Ok(())
}

#[test]
fn an_opening_expires_with_its_launch() {
    let access = BrowserAccess::default();
    let opening: Opening = serde_json::from_value(opening("payout")).unwrap();
    let long_ago = Instant::now()
        .checked_sub(LAUNCH_AGE)
        .expect("this computer has run for a minute");
    let clock: Clock = Arc::new(|| 5);
    let own = access.watch(session_at(5), &clock);
    let name = access
        .hold_opening(opening, own.identity(), long_ago)
        .unwrap();
    assert_eq!(access.take_opening(&name, &own).unwrap(), None);
}

#[test]
fn launch_expiry_rotation_and_restart_consume_or_refuse_proofs() {
    let service = BrowserAccess::default();
    let now = Instant::now();
    let expired = service
        .issue(FOLDERS.into(), None, TEST_SECRET, now)
        .unwrap();
    let refusal = service
        .redeem(&expired, TEST_SECRET, now + LAUNCH_AGE)
        .err();
    assert_eq!(refusal, Some(AdminCode::AdminSessionInvalid));
    let forged = "f".repeat(64);
    assert!(matches!(
        service.redeem(&forged, TEST_SECRET, now),
        Err(AdminCode::AdminSessionInvalid)
    ));
    let issued = service
        .issue(FOLDERS.into(), None, TEST_SECRET, now)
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
