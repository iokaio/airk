// SPDX-License-Identifier: Apache-2.0
//! Evidence for a signed-in browser over a real loopback listener: the launch,
//! the handover, one read, the entries that must refuse, and the sign-out.
use super::*;
use crate::admin_plane::{AdminPlane, BrowserEvidenceRead};
use airk_core::service::ControlResponse;
use airk_endpoint::admin_contract::{AdminCode, FailureEnvelope};
use airk_ipc::http_access::{self, LaunchReply};
use http_body_util::{BodyExt, Limited};
use hyper::{body::Incoming, client::conn::http1};
use serde_json::{Value, json};

const READ: &str = "/admin/api/v1/call/evidence.read";
const EXPRESSION: &str = "/admin/api/v1/call/airk.search-expression/1";
/// More than the sockets of one connection hold, so a reply is still being
/// written when the browser signs out.
const LONG_TEXT: usize = 12 * 1024 * 1024;

fn search(query: &str) -> Value {
    json!({
        "base": {"kind": "named", "name": "group:Payouts"},
        "operation": {"op": "search", "input": {"query": query}}
    })
}

fn reply(text: &str) -> ControlResponse {
    serde_json::from_value(json!({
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
                    "text": text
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
    }))
    .expect("the written reply decodes")
}

pub(super) struct Browser {
    pub(super) port: u16,
    pub(super) cookie: Option<String>,
}

/// One response and the connection that is still writing it.
struct Exchange {
    response: Response<Incoming>,
    _sender: http1::SendRequest<Full<Bytes>>,
    driver: tokio::task::JoinHandle<Result<(), hyper::Error>>,
}

impl Drop for Exchange {
    fn drop(&mut self) {
        self.driver.abort();
    }
}

impl Browser {
    pub(super) fn request(&self, method: &str, path: &str, body: &Value) -> Request<Full<Bytes>> {
        let host = format!("127.0.0.1:{}", self.port);
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header("host", &host);
        if method == "POST" {
            request = request
                .header("origin", format!("http://{host}"))
                .header("sec-fetch-site", "same-origin")
                .header("content-type", "application/json")
                .header("x-airk-request", "1");
        }
        if let Some(cookie) = &self.cookie {
            request = request.header("cookie", cookie);
        }
        let body = if body.is_null() {
            Bytes::new()
        } else {
            Bytes::from(body.to_string())
        };
        request.body(Full::new(body)).unwrap()
    }

    async fn send(&self, request: Request<Full<Bytes>>) -> anyhow::Result<Exchange> {
        let socket = tokio::net::TcpSocket::new_v4()?;
        // A slow reader: the listener must wait for this side.
        socket.set_recv_buffer_size(64 * 1024)?;
        let socket = socket
            .connect((std::net::Ipv4Addr::LOCALHOST, self.port).into())
            .await?;
        let (mut sender, connection) = http1::Builder::new()
            .max_buf_size(64 * 1024)
            .handshake(TokioIo::new(socket))
            .await?;
        let driver = tokio::spawn(connection);
        let response =
            tokio::time::timeout(Duration::from_secs(20), sender.send_request(request)).await??;
        Ok(Exchange {
            response,
            _sender: sender,
            driver,
        })
    }

    pub(super) async fn text(
        &self,
        request: Request<Full<Bytes>>,
    ) -> anyhow::Result<(u16, String)> {
        let mut exchange = self.send(request).await?;
        let status = exchange.response.status().as_u16();
        let body = exchange.response.body_mut().collect().await?.to_bytes();
        Ok((status, String::from_utf8(body.to_vec())?))
    }

    /// Why an entry did not redirect: its status and the typed Admin code. It
    /// repeats no other part of the exchange, so no address, account, link or
    /// token can reach a log.
    async fn entry_refusal(mut entered: Exchange) -> String {
        let status = entered.response.status().as_u16();
        let body = Limited::new(entered.response.body_mut(), 4 * 1024).collect();
        let code = match tokio::time::timeout(Duration::from_secs(20), body).await {
            Ok(Ok(body)) => serde_json::from_slice::<FailureEnvelope>(&body.to_bytes())
                .ok()
                .and_then(|failure| AdminCode::parse(&failure.error.code)),
            _ => None,
        };
        format!("entry status {status}, Admin code {code:?}")
    }

    /// `airk open workbench --query …`, then the browser follows the address.
    pub(super) async fn sign_in(&mut self, token: &str, opening: Value) -> anyhow::Result<String> {
        // The CLI asks for the address. It has the access secret and no cookie.
        self.cookie = None;
        let mut launch = self.request(
            "POST",
            http_access::LAUNCH_PATH,
            &json!({"target": "/admin/workbench", "opening": opening}),
        );
        launch.headers_mut().insert(
            http::header::AUTHORIZATION,
            format!("Bearer {token}").parse()?,
        );
        let (status, body) = self.text(launch).await?;
        anyhow::ensure!(status == 200, "launch {status}: {body}");
        let LaunchReply { proof } = serde_json::from_str(&body)?;
        let enter = format!("{}?l={proof}", http_access::ENTER_PATH);
        let entered = self.send(self.request("GET", &enter, &Value::Null)).await?;
        if entered.response.status() != 303 {
            anyhow::bail!(Self::entry_refusal(entered).await);
        }
        let headers = entered.response.headers();
        let cookie = headers[http::header::SET_COOKIE].to_str()?;
        self.cookie = cookie.split_once(';').map(|(cookie, _)| cookie.to_owned());
        Ok(headers[http::header::LOCATION].to_str()?.to_owned())
    }
}

#[tokio::test]
async fn search_expression_requires_a_live_session_over_the_loopback_listener() -> anyhow::Result<()>
{
    let listener = Listener::start(
        |_, _| Box::pin(async { panic!("expressions do not read evidence") }),
        Arc::new(PassDelivery),
    )?;
    let journey = async {
        let mut browser = Browser { port: listener.port, cookie: None };
        let parse = json!({"op": "parse", "expr": "'settlement date' NOT ext:.md"});
        let ask = |browser: &Browser, body: &Value| browser.request("POST", EXPRESSION, body);
        assert_eq!(browser.text(ask(&browser, &parse)).await?.0, 401);
        browser.sign_in(&listener.token, json!({"base": null, "search": null})).await?;
        let (status, response) = browser.text(ask(&browser, &parse)).await?;
        assert_eq!(status, 200, "{response}");
        let response: Value = serde_json::from_str(&response)?;
        let fields = json!({"query": "settlement date", "match": "phrase", "kind": null, "filters": {"exclude_extensions": [".md"]}});
        assert_eq!(response["result"]["reply"]["fields"], fields);
        let format = json!({"op": "format", "fields": fields});
        let (status, canonical) = browser.text(ask(&browser, &format)).await?;
        assert_eq!(status, 200, "{canonical}");
        let canonical: Value = serde_json::from_str(&canonical)?;
        assert_eq!(canonical["result"]["reply"]["expr"], "\"settlement date\" NOT ext:.md");
        assert_eq!(canonical["result"]["reply"]["fields"], fields);

        let oversized = json!({"op": "parse", "expr": "x".repeat(64 * 1024)});
        assert_eq!(browser.text(ask(&browser, &oversized)).await?.0, 413);
        let logout = browser.request("POST", "/admin/api/v1/session/logout", &Value::Null);
        assert_eq!(browser.text(logout).await?.0, 204);
        assert_eq!(browser.text(ask(&browser, &parse)).await?.0, 401);
        Ok(())
    }.await;
    listener.stop().await?;
    journey
}

/// The Host and the Origin are checked before the account, so these codes do
/// not depend on its proof.
#[tokio::test]
async fn a_refused_entry_names_its_code_and_nothing_else_of_the_exchange() -> anyhow::Result<()> {
    let listener = Listener::start(
        |_, _| Box::pin(async { panic!("an entry reads no evidence") }),
        Arc::new(PassDelivery),
    )?;
    let journey = async {
        let browser = Browser {
            port: listener.port,
            cookie: None,
        };
        let enter = format!("{}?l=unused-link", http_access::ENTER_PATH);
        for (name, value, refusal) in [
            (
                "host",
                "elsewhere.invalid",
                "entry status 403, Admin code Some(AdminHostRefused)",
            ),
            (
                "origin",
                "http://elsewhere.invalid",
                "entry status 403, Admin code Some(AdminOriginRefused)",
            ),
        ] {
            let mut request = browser.request("GET", &enter, &Value::Null);
            request.headers_mut().insert(name, value.parse()?);
            let entered = browser.send(request).await?;
            assert_eq!(Browser::entry_refusal(entered).await, refusal);
        }
        Ok(())
    }
    .await;
    listener.stop().await?;
    journey
}

#[tokio::test]
async fn a_signed_in_browser_reads_until_it_signs_out() -> anyhow::Result<()> {
    let held = BoundEndpoint::bind(None)?;
    let port = held.port()?;
    let f = fixture(port)?;
    let root = f._root.path();
    crate::local_ipc::prepare_root(&root.join("http-1"))?;
    http_access::initialize(root, &f.endpoint)?;
    let token = http_access::load(root, &f.endpoint)?;
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = reads.clone();
    f.gateway.set_admin(Arc::new(
        AdminPlane::new(
            Arc::new(|_| Box::pin(async { anyhow::bail!("unexpected native dispatch") })),
            f.endpoint.service_instance,
        )
        .with_browser_access(root.to_owned(), f.endpoint.clone())
        .with_delivery_guard_factory(Arc::new(|_| Ok(Arc::new(PassDelivery))))
        .with_browser_evidence(Arc::new(move |read, _| {
            counted.fetch_add(1, Ordering::SeqCst);
            let BrowserEvidenceRead::Read(request) = read else {
                panic!("a read");
            };
            let airk_core::evidence_read::EvidenceOperation::Search(input) = &request.operation
            else {
                panic!("a search");
            };
            let answer = if input.query == "long" {
                reply(&"x".repeat(LONG_TEXT))
            } else {
                reply("pub fn settle_payout()")
            };
            Box::pin(async move { answer })
        })),
    ));
    let shutdown = CancellationToken::new();
    let stop = shutdown.clone();
    let gateway = f.gateway.clone();
    let serve = tokio::spawn(async move { gateway.run(held, stop).await });

    let journey = async {
        let stranger = Browser { port, cookie: None };
        let mut browser = Browser { port, cookie: None };
        let location = browser
            .sign_in(
                &token,
                json!({"base": search("x")["base"], "search": {"query": "settlement window"}}),
            )
            .await
            .context("the first sign-in")?;
        let name = location
            .strip_prefix("/admin/workbench#open=")
            .context("the address names no opening")?;

        // The page takes the search over once.
        let open = |browser: &Browser| {
            browser.request(
                "POST",
                "/admin/api/v1/session/opening",
                &json!({"open": name}),
            )
        };
        assert_eq!(stranger.text(open(&stranger)).await?.0, 401);
        let (status, taken) = browser.text(open(&browser)).await?;
        assert_eq!(status, 200, "{taken}");
        let taken: Value = serde_json::from_str(&taken)?;
        assert_eq!(
            taken["result"]["opening"]["search"]["query"],
            "settlement window"
        );
        let (_, again) = browser.text(open(&browser)).await?;
        assert!(again.contains("\"opening\":null"), "{again}");

        let ask = |browser: &Browser, query| browser.request("POST", READ, &search(query));
        let (status, body) = browser.text(ask(&browser, "short")).await?;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("settle_payout"), "{body}");
        assert_eq!(reads.load(Ordering::SeqCst), 1);

        // No session, another page, a program's bearer and every other
        // address: none of them can name a base.
        assert_eq!(stranger.text(ask(&stranger, "short")).await?.0, 401);
        let mut foreign = ask(&browser, "short");
        foreign
            .headers_mut()
            .insert("origin", "http://elsewhere.invalid".parse()?);
        assert_eq!(browser.text(foreign).await?.0, 403);
        let mut bearer = ask(&stranger, "short");
        bearer.headers_mut().insert(
            http::header::AUTHORIZATION,
            format!("Bearer {token}").parse()?,
        );
        assert_eq!(stranger.text(bearer).await?.0, 401);
        for path in [
            "/mcp",
            "/api/v1/tools/airk_search",
            "/api/v1/evidence",
            "/admin/api/v1/call/search.call",
            "/admin/api/v1/spaces/prj_01010101010101010101010101010101/call/evidence.read",
        ] {
            let (status, body) = browser
                .text(browser.request("POST", path, &search("short")))
                .await?;
            assert!(!body.contains("settle_payout"), "{path} {status}: {body}");
        }
        assert_eq!(
            reads.load(Ordering::SeqCst),
            1,
            "another route read evidence"
        );

        // A long reply is on its way when the person signs out.
        let mut long = browser.send(ask(&browser, "long")).await?;
        assert_eq!(long.response.status(), 200);
        let first = long
            .response
            .body_mut()
            .frame()
            .await
            .context("the reply has no body")??;
        let mut received = first.into_data().map_or(0, |data| data.len());
        assert!(received > 0);
        let (status, _) = browser
            .text(browser.request("POST", "/admin/api/v1/session/logout", &Value::Null))
            .await?;
        assert_eq!(status, 204);
        let ended = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                match long.response.body_mut().frame().await {
                    Some(Ok(frame)) => received += frame.into_data().map_or(0, |data| data.len()),
                    Some(Err(_)) => break true,
                    None => break false,
                }
            }
        })
        .await?;
        assert!(ended, "the reply completed after the sign-out");
        assert!(received < LONG_TEXT, "{received} bytes left the service");

        // The program's token and its own route go on as before.
        let mut program = stranger.request("POST", "/mcp", &json!({}));
        for name in ["origin", "sec-fetch-site", "x-airk-request"] {
            program.headers_mut().remove(name);
        }
        program.headers_mut().insert(
            http::header::AUTHORIZATION,
            format!("Bearer {token}").parse()?,
        );
        let (status, body) = stranger.text(program).await?;
        assert!(!matches!(status, 401 | 403), "{status}: {body}");

        // A replaced access secret ends the session at the next request.
        browser
            .sign_in(&token, json!({"base": null, "search": null}))
            .await
            .context("the sign-in after the sign-out")?;
        assert_eq!(browser.text(ask(&browser, "short")).await?.0, 200);
        http_access::rotate(root, &f.endpoint)?;
        assert_eq!(browser.text(ask(&browser, "short")).await?.0, 401);
        assert_eq!(reads.load(Ordering::SeqCst), 3);
        Ok::<_, anyhow::Error>(())
    }
    .await;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(10), serve).await???;
    journey
}

#[tokio::test]
async fn closing_an_admin_request_ends_the_work_behind_it() -> anyhow::Result<()> {
    struct Work(Option<tokio::sync::oneshot::Sender<()>>);
    impl Drop for Work {
        fn drop(&mut self) {
            let _ = self.0.take().unwrap().send(());
        }
    }
    let held = BoundEndpoint::bind(None)?;
    let port = held.port()?;
    let f = fixture(port)?;
    let root = f._root.path();
    crate::local_ipc::prepare_root(&root.join("http-1"))?;
    http_access::initialize(root, &f.endpoint)?;
    let token = http_access::load(root, &f.endpoint)?;
    let (begun, mut begins) = tokio::sync::mpsc::unbounded_channel();
    f.gateway.set_admin(Arc::new(
        AdminPlane::new(
            Arc::new(move |_| {
                let begun = begun.clone();
                Box::pin(async move {
                    let (ended, end) = tokio::sync::oneshot::channel();
                    let _work = Work(Some(ended));
                    begun.send(end)?;
                    std::future::pending().await
                })
            }),
            f.endpoint.service_instance,
        )
        .with_browser_access(root.to_owned(), f.endpoint.clone()),
    ));
    let shutdown = CancellationToken::new();
    let stop = shutdown.clone();
    let gateway = f.gateway.clone();
    let serve = tokio::spawn(async move { gateway.run(held, stop).await });
    let journey = async {
        let mut browser = Browser { port, cookie: None };
        browser
            .sign_in(&token, json!({"base": null, "search": null}))
            .await?;
        let read = browser.request(
            "POST",
            "/admin/api/v1/call/service.health",
            &json!("health"),
        );
        let page = async {
            let answered = browser.text(read).await;
            anyhow::bail!("the work never answers: {answered:?}")
        };
        // The request is dropped as soon as the work behind it has begun.
        let mut end = tokio::select! {
            answered = page => return answered,
            begun = begins.recv() => begun.context("no work began")?,
        };
        tokio::time::timeout(Duration::from_secs(20), &mut end).await??;
        Ok(())
    }
    .await;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(10), serve).await???;
    journey
}

/// A listener whose reader and delivery guard a test supplies.
struct Listener {
    fixture: Fixture,
    port: u16,
    token: String,
    shutdown: CancellationToken,
    serve: tokio::task::JoinHandle<anyhow::Result<()>>,
    /// Counts the admissions of this listener.
    admitted: tokio::sync::watch::Receiver<usize>,
}

impl Listener {
    fn start(
        read: impl Fn(
            AdminPlane,
            ReadAttemptContext,
        ) -> Pin<Box<dyn Future<Output = ControlResponse> + Send>>
        + Send
        + Sync
        + 'static,
        guard: Arc<dyn airk_mcp::read_attempt::ReadDeliveryGuard>,
    ) -> anyhow::Result<Self> {
        let held = BoundEndpoint::bind(None)?;
        let port = held.port()?;
        let fixture = fixture(port)?;
        let root = fixture._root.path();
        crate::local_ipc::prepare_root(&root.join("http-1"))?;
        http_access::initialize(root, &fixture.endpoint)?;
        let token = http_access::load(root, &fixture.endpoint)?;
        let own: Arc<std::sync::OnceLock<AdminPlane>> = Arc::default();
        let (seen, admitted) = tokio::sync::watch::channel(0);
        let plane = AdminPlane::new(
            Arc::new(|_| Box::pin(async { anyhow::bail!("unexpected native dispatch") })),
            fixture.endpoint.service_instance,
        )
        .watch_admissions(seen)
        .with_browser_access(root.to_owned(), fixture.endpoint.clone());
        let _ = own.set(plane.clone());
        fixture.gateway.set_admin(Arc::new(
            plane
                .with_delivery_guard_factory(Arc::new(move |_| Ok(guard.clone())))
                .with_browser_evidence(Arc::new(move |_, context| {
                    read(own.get().unwrap().clone(), context)
                })),
        ));
        let shutdown = CancellationToken::new();
        let stop = shutdown.clone();
        let gateway = fixture.gateway.clone();
        let serve = tokio::spawn(async move { gateway.run(held, stop).await });
        Ok(Self {
            fixture,
            port,
            token,
            shutdown,
            serve,
            admitted,
        })
    }

    /// One connection of the same gateway over `socket`, which a test controls.
    fn serve_over(&self, socket: Held) -> tokio::task::JoinHandle<()> {
        let peer = crate::admin_plane::ConnectionPeer::proven(
            airk_endpoint::admin_contract::PeerProof::SameUser,
        );
        tokio::spawn(
            self.fixture
                .gateway
                .clone()
                .serve_accepted(socket, Some(peer)),
        )
    }

    async fn stop(self) -> anyhow::Result<()> {
        self.shutdown.cancel();
        tokio::time::timeout(Duration::from_secs(10), self.serve).await???;
        drop(self.fixture);
        Ok(())
    }
}

/// A server's socket that takes nothing until a test lets it.
struct Held {
    inner: tokio::io::DuplexStream,
    /// How many writes were refused so far.
    refused: tokio::sync::watch::Sender<usize>,
    open: Arc<std::sync::atomic::AtomicBool>,
    waker: Arc<Mutex<Option<std::task::Waker>>>,
}

/// The test's side of a [`Held`] socket.
struct Hold {
    client: tokio::io::DuplexStream,
    refused: tokio::sync::watch::Receiver<usize>,
    open: Arc<std::sync::atomic::AtomicBool>,
    waker: Arc<Mutex<Option<std::task::Waker>>>,
}

impl Hold {
    fn new() -> (Held, Self) {
        let (inner, client) = tokio::io::duplex(1024 * 1024);
        let (refused, seen) = tokio::sync::watch::channel(0);
        let open = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let waker = Arc::new(Mutex::new(None));
        let held = Held {
            inner,
            refused,
            open: open.clone(),
            waker: waker.clone(),
        };
        let hold = Self {
            client,
            refused: seen,
            open,
            waker,
        };
        (held, hold)
    }

    fn release(&self) {
        self.open.store(true, Ordering::SeqCst);
        self.wake();
    }

    fn wake(&self) {
        if let Some(waker) = self.waker.lock().unwrap().take() {
            waker.wake();
        }
    }
}

impl AsyncRead for Held {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for Held {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        *this.waker.lock().unwrap() = Some(cx.waker().clone());
        if !this.open.load(Ordering::SeqCst) {
            this.refused.send_modify(|count| *count += 1);
            return Poll::Pending;
        }
        Pin::new(&mut this.inner).poll_write(cx, bytes)
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

/// One request of a signed-in page, as the browser writes it.
fn written(browser: &Browser, path: &str, body: &str) -> String {
    let port = browser.port;
    format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\nSec-Fetch-Site: same-origin\r\nContent-Type: application/json\r\nX-AIRK-Request: 1\r\nCookie: {}\r\nContent-Length: {}\r\n\r\n{body}",
        browser.cookie.as_deref().unwrap_or_default(),
        body.len()
    )
}

/// Every byte that the listener sends for one request, up to the end of the
/// connection. `between` runs after the head and the first half of the body.
async fn raw(
    browser: &Browser,
    path: &str,
    body: &str,
    between: impl Future<Output = ()>,
) -> anyhow::Result<String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let port = browser.port;
    let mut socket = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let request = written(browser, path, body);
    let (first, rest) = request.split_at(request.len() - body.len().div_ceil(2));
    socket.write_all(first.as_bytes()).await?;
    between.await;
    socket.write_all(rest.as_bytes()).await?;
    let mut bytes = Vec::new();
    let end = tokio::time::timeout(Duration::from_secs(20), async {
        let mut buffer = [0; 4096];
        loop {
            match socket.read(&mut buffer).await {
                Ok(0) => break true,
                Ok(count) => bytes.extend_from_slice(&buffer[..count]),
                Err(_) => break false,
            }
            // A connection that stays open ends with its complete reply.
            if let Some((head, body)) = split(&bytes)
                && head.contains(&format!("content-length: {}\r\n", body.len()))
            {
                break true;
            }
        }
    })
    .await?;
    anyhow::ensure!(end, "the connection broke after {} bytes", bytes.len());
    Ok(String::from_utf8(bytes)?)
}

fn split(bytes: &[u8]) -> Option<(String, &[u8])> {
    let at = bytes.windows(4).position(|four| four == b"\r\n\r\n")? + 4;
    Some((
        String::from_utf8_lossy(&bytes[..at]).to_ascii_lowercase(),
        &bytes[at..],
    ))
}

/// The complete reply: its status and its JSON body of the stated length.
fn complete(reply: &str) -> anyhow::Result<(u16, Value)> {
    let (head, body) =
        split(reply.as_bytes()).with_context(|| format!("a complete head: {reply:?}"))?;
    anyhow::ensure!(
        head.contains(&format!("content-length: {}\r\n", body.len())),
        "{head} is followed by {} bytes",
        body.len()
    );
    let status = head.split(' ').nth(1).context("a status")?.parse()?;
    Ok((status, serde_json::from_slice(body)?))
}

/// Lets every check pass and refuses the first write: the folder's access ends
/// exactly there.
struct RevokedAtTheWrite;
impl airk_mcp::read_attempt::ReadDeliveryGuard for RevokedAtTheWrite {
    fn bindings_digest(&self) -> Sha256Digest {
        Sha256Digest::from_bytes([0; 32])
    }
    fn poll(
        &self,
        _: &mut dyn FnMut() -> Poll<std::io::Result<usize>>,
    ) -> Poll<std::io::Result<usize>> {
        Poll::Ready(Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "scoped read unavailable",
        )))
    }
}

#[tokio::test]
async fn access_that_ends_before_the_first_byte_leaves_one_complete_refusal() -> anyhow::Result<()>
{
    let refused = |reply: &str| -> anyhow::Result<()> {
        assert!(!reply.contains("settle_payout"), "{reply}");
        let (status, body) = complete(reply)?;
        assert_eq!(status, 409, "{body}");
        assert_eq!(body["error"]["code"], "scoped_read_unavailable");
        assert_eq!(body["error"]["native"]["status"], "evidence_read_failed");
        Ok(())
    };
    // The person signs out while the service reads.
    let listener = Listener::start(
        |plane, _| {
            Box::pin(async move {
                plane.sign_out_for_test().await;
                reply("pub fn settle_payout()")
            })
        },
        Arc::new(PassDelivery),
    )?;
    let mut browser = Browser {
        port: listener.port,
        cookie: None,
    };
    let nothing = json!({"base": null, "search": null});
    browser.sign_in(&listener.token, nothing.clone()).await?;
    let ask = search("short").to_string();
    refused(&raw(&browser, READ, &ask, async {}).await?)?;
    // The connection ended with it, and the next request is judged afresh.
    let next = raw(&browser, READ, &ask, async {}).await?;
    assert_eq!(complete(&next)?.0, 401);
    listener.stop().await?;

    // The folder is withdrawn after the last check and before the first byte.
    let listener = Listener::start(
        |_, _| Box::pin(async { reply("pub fn settle_payout()") }),
        Arc::new(RevokedAtTheWrite),
    )?;
    browser.port = listener.port;
    browser.sign_in(&listener.token, nothing).await?;
    refused(&raw(&browser, READ, &ask, async {}).await?)?;
    listener.stop().await
}

#[tokio::test]
async fn an_opening_whose_body_waits_through_a_sign_out_is_never_delivered() -> anyhow::Result<()> {
    let listener = Listener::start(
        |_, _| Box::pin(async { panic!("an opening is not a read") }),
        Arc::new(PassDelivery),
    )?;
    let (port, token) = (listener.port, listener.token.as_str());
    let mut browser = Browser { port, cookie: None };
    let mut other = Browser { port, cookie: None };
    let opening = json!({"base": search("x")["base"], "search": {"query": "settlement window"}});
    let location = browser.sign_in(token, opening).await?;
    let name = location
        .strip_prefix("/admin/workbench#open=")
        .context("opening")?;
    let body = json!({ "open": name }).to_string();
    let path = "/admin/api/v1/session/opening";

    // Another browser of this account gets nothing and uses nothing up.
    other
        .sign_in(token, json!({"base": null, "search": null}))
        .await?;
    let (status, empty) = complete(&raw(&other, path, &body, async {}).await?)?;
    assert_eq!((status, &empty["result"]), (200, &json!({"opening": null})));

    let before = *listener.admitted.borrow();
    let mut admitted = listener.admitted.clone();
    let ended = raw(&browser, path, &body, async {
        // The service has admitted this session, and now waits for the body.
        let seen = admitted.wait_for(|count| *count > before);
        assert!(
            tokio::time::timeout(Duration::from_secs(20), seen)
                .await
                .unwrap()
                .is_ok()
        );
        let logout = other.request("POST", "/admin/api/v1/session/logout", &Value::Null);
        assert_eq!(other.text(logout).await.unwrap().0, 204);
    })
    .await?;
    assert!(!ended.contains("settlement"), "{ended}");
    assert_eq!(complete(&ended)?.0, 401);
    listener.stop().await
}

/// A reader that stops taking bytes does not keep a read past its own limit.
#[tokio::test]
async fn a_stalled_reply_ends_at_the_limit_that_the_page_asked_for() -> anyhow::Result<()> {
    let deadline: Arc<Mutex<Option<Instant>>> = Arc::default();
    let kept = deadline.clone();
    let listener = Listener::start(
        move |_, context| {
            *kept.lock().unwrap() = Some(context.deadline());
            Box::pin(async { reply(&"x".repeat(LONG_TEXT)) })
        },
        Arc::new(PassDelivery),
    )?;
    let mut browser = Browser {
        port: listener.port,
        cookie: None,
    };
    browser
        .sign_in(&listener.token, json!({"base": null, "search": null}))
        .await?;
    let mut ask = search("long");
    ask["limits"] = json!({"time_ms": 2_000});
    let mut long = browser.send(browser.request("POST", READ, &ask)).await?;
    assert_eq!(long.response.status(), 200);
    let deadline = deadline.lock().unwrap().context("the read ran")?;
    tokio::time::sleep_until(deadline.into()).await;
    let ended = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match long.response.body_mut().frame().await {
                Some(Ok(_)) => {}
                Some(Err(_)) => break true,
                None => break false,
            }
        }
    })
    .await?;
    assert!(ended, "the reply completed after its limit");
    listener.stop().await
}

/// The access secret is replaced after the service made its reply, while the
/// socket does not take the first byte yet.
#[tokio::test]
async fn a_secret_replaced_before_a_blocked_first_byte_leaves_the_refusal() -> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = Listener::start(
        |_, _| Box::pin(async { reply("pub fn settle_payout()") }),
        Arc::new(PassDelivery),
    )?;
    let mut browser = Browser {
        port: listener.port,
        cookie: None,
    };
    let opening = json!({"base": search("x")["base"], "search": {"query": "settlement window"}});
    let location = browser.sign_in(&listener.token, opening).await?;
    let name = location
        .strip_prefix("/admin/workbench#open=")
        .context("opening")?;
    // The reply of a read, and then that of an opening.
    let read = (READ, search("short").to_string(), 409);
    let taken = json!({ "open": name }).to_string();
    let opening = ("/admin/api/v1/session/opening", taken, 401);
    let mut held = Vec::new();
    for (path, body, status) in [read, opening] {
        let (socket, mut hold) = Hold::new();
        let connection = listener.serve_over(socket);
        let request = written(&browser, path, &body);
        hold.client.write_all(request.as_bytes()).await?;
        let blocked = hold.refused.wait_for(|count| *count > 0);
        tokio::time::timeout(Duration::from_secs(20), blocked).await??;
        held.push((hold, connection, status));
    }
    http_access::rotate(listener.fixture._root.path(), &listener.fixture.endpoint)?;
    for (mut hold, connection, status) in held {
        hold.release();
        let mut bytes = Vec::new();
        let read = hold.client.read_to_end(&mut bytes);
        tokio::time::timeout(Duration::from_secs(20), read).await??;
        let sent = String::from_utf8(bytes)?;
        assert!(!sent.contains("settle"), "{sent}");
        assert_eq!(complete(&sent)?.0, status, "{sent}");
        tokio::time::timeout(Duration::from_secs(20), connection).await??;
    }
    listener.stop().await
}

/// A socket that never takes the reply does not keep the request. Nothing makes
/// it ready again: the connection ends at the deadline by itself.
#[tokio::test]
async fn a_socket_that_stays_blocked_ends_at_the_deadline_of_the_reply() -> anyhow::Result<()> {
    use tokio::io::AsyncWriteExt;
    for signed_out in [false, true] {
        let context: Arc<Mutex<Option<ReadAttemptContext>>> = Arc::default();
        let kept = context.clone();
        let listener = Listener::start(
            move |_, context| {
                *kept.lock().unwrap() = Some(context);
                Box::pin(async { reply("pub fn settle_payout()") })
            },
            Arc::new(PassDelivery),
        )?;
        let mut browser = Browser {
            port: listener.port,
            cookie: None,
        };
        let nothing = json!({"base": null, "search": null});
        browser.sign_in(&listener.token, nothing).await?;
        let mut ask = search("short");
        ask["limits"] = json!({"time_ms": 3_000});
        let (socket, mut hold) = Hold::new();
        let connection = listener.serve_over(socket);
        let request = written(&browser, READ, &ask.to_string());
        hold.client.write_all(request.as_bytes()).await?;
        let blocked = hold.refused.wait_for(|count| *count > 0);
        let tries = *tokio::time::timeout(Duration::from_secs(20), blocked).await??;
        if signed_out {
            // Now the fixed refusal takes the place of the reply, and is stuck too.
            let logout = browser.request("POST", "/admin/api/v1/session/logout", &Value::Null);
            assert_eq!(browser.text(logout).await?.0, 204);
            hold.wake();
            let blocked = hold.refused.wait_for(|count| *count > tries);
            tokio::time::timeout(Duration::from_secs(20), blocked).await??;
        }
        let context = context.lock().unwrap().take().context("the read ran")?;
        assert!(!connection.is_finished() && !context.cancellation().is_cancelled());
        tokio::time::timeout(Duration::from_secs(20), connection)
            .await
            .with_context(|| format!("still blocked, signed out: {signed_out}"))??;
        assert!(Instant::now() >= context.deadline());
        // The request gave back what it held.
        assert!(context.cancellation().is_cancelled());
        listener.stop().await?;
    }
    Ok(())
}
