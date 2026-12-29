// SPDX-License-Identifier: Apache-2.0
mod agent_usage;
mod browser_evidence;
mod browser_skills;
use super::*;
use airk_core::{
    identity::Sha256Digest,
    index_catalog::{CatalogRevision, QueryProjectId},
    service_http::{EndpointState, LoopbackMcpUrl},
};
use airk_endpoint::http_endpoint::InstallationBinding;
use airk_mcp::remote::{RemoteFuture, RemoteTools};
use anyhow::Context as _;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Echo;
struct PassDelivery;
impl airk_mcp::read_attempt::ReadDeliveryGuard for PassDelivery {
    fn bindings_digest(&self) -> Sha256Digest {
        Sha256Digest::from_bytes([0; 32])
    }
    fn poll(
        &self,
        effect: &mut dyn FnMut() -> Poll<std::io::Result<usize>>,
    ) -> Poll<std::io::Result<usize>> {
        effect()
    }
}
struct PolicyIo {
    inner: CountWrites,
    policy: Arc<Mutex<u64>>,
    armed: Arc<AtomicBool>,
}
impl AsyncRead for PolicyIo {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_read(cx, buffer)
    }
}
impl AsyncWrite for PolicyIo {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        if this.armed.load(Ordering::SeqCst) {
            assert!(
                this.policy.try_lock().is_err(),
                "Store policy was released before the actual socket write poll"
            );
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
struct PolicyDelivery {
    current: Arc<Mutex<u64>>,
    expected: u64,
    polls: Arc<AtomicUsize>,
}
impl airk_mcp::read_attempt::ReadDeliveryGuard for PolicyDelivery {
    fn bindings_digest(&self) -> Sha256Digest {
        Sha256Digest::from_bytes([1; 32])
    }
    fn poll(
        &self,
        effect: &mut dyn FnMut() -> Poll<std::io::Result<usize>>,
    ) -> Poll<std::io::Result<usize>> {
        self.polls.fetch_add(1, Ordering::SeqCst);
        let current = self.current.lock().unwrap();
        if *current != self.expected {
            return Poll::Ready(Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "native policy changed",
            )));
        }
        effect()
    }
}

#[tokio::test]
async fn abandoned_native_validation_retains_its_bounded_blocking_capacity() -> anyhow::Result<()> {
    let mut f = fixture(57421)?;
    let block = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    struct Release(Arc<(Mutex<bool>, std::sync::Condvar)>);
    impl Drop for Release {
        fn drop(&mut self) {
            *self.0.0.lock().unwrap() = true;
            self.0.1.notify_all();
        }
    }
    let release = Release(block.clone());
    let started = Arc::new(AtomicUsize::new(0));
    let observed = started.clone();
    Arc::get_mut(&mut f.gateway.0).unwrap().validate = Arc::new(move |context| {
        let block = block.clone();
        let started = observed.clone();
        Box::pin(async move {
            let guard = context.lifetime_guard();
            tokio::task::spawn_blocking(move || {
                let _guard = guard;
                started.fetch_add(1, Ordering::SeqCst);
                let (open, wake) = &*block;
                let mut open = open.lock().unwrap();
                while !*open {
                    open = wake.wait(open).unwrap();
                }
                Ok(Arc::new(|| Ok(Arc::new(Echo) as Arc<dyn RemoteTools>))
                    as AuthenticatedBackendFactory)
            })
            .await?
        })
    });
    let mut callers = Vec::new();
    for expected in 1..=AUTH_TASKS {
        let gateway = f.gateway.clone();
        let input = request(&f, "/api/v1/tools/search");
        callers.push(tokio::spawn(async move {
            gateway.handle(input, CancellationToken::new()).await
        }));
        tokio::time::timeout(Duration::from_secs(10), async {
            while started.load(Ordering::SeqCst) < expected {
                tokio::task::yield_now().await;
            }
        })
        .await?;
    }
    for caller in callers {
        caller.abort();
        let _ = caller.await;
    }
    assert_eq!(f.gateway.0.validation.available_permits(), 0);
    let refused = f
        .gateway
        .handle(
            request(&f, "/api/v1/tools/search"),
            CancellationToken::new(),
        )
        .await;
    assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: serde_json::Value =
        serde_json::from_slice(&refused.into_body().collect().await?.to_bytes())?;
    assert_eq!(body["error"]["code"], "native_validation_busy");
    drop(release);
    tokio::time::timeout(Duration::from_secs(10), async {
        while f.gateway.0.validation.available_permits() != AUTH_TASKS {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    f.gateway.close().await;
    Ok(())
}

impl RemoteTools for Echo {
    fn call(
        &self,
        name: String,
        args: serde_json::Map<String, serde_json::Value>,
    ) -> RemoteFuture<'_> {
        Box::pin(async move {
            // Simulate a read that occupies its slot until completion.
            if let Some(seconds) = args.get("hold_seconds").and_then(serde_json::Value::as_u64) {
                tokio::time::sleep(Duration::from_secs(seconds)).await;
            }
            Ok(
                serde_json::json!({"content":[],"structuredContent":{"tool":name,"args":args,"future":{"retained":true}},"isError":false}),
            )
        })
    }
}
struct Fixture {
    _root: tempfile::TempDir,
    endpoint: EndpointDescriptor,
    gateway: Gateway,
    token: String,
    checks: Arc<AtomicUsize>,
    fenced: Arc<AtomicBool>,
}
fn fixture(port: u16) -> anyhow::Result<Fixture> {
    fixture_with_instance(port, Incarnation::from_bytes([3; 16]))
}

fn fixture_with_instance(port: u16, instance: Incarnation) -> anyhow::Result<Fixture> {
    fixture_connecting(port, instance, Arc::new(|| Ok(Arc::new(()))))
}

fn fixture_connecting(
    port: u16,
    instance: Incarnation,
    connect: AdmitRequest,
) -> anyhow::Result<Fixture> {
    let root = airk_host::test_support::tempdir()?;
    let path = root.path().join("http");
    crate::local_ipc::prepare_root(&path)?;
    let binding = InstallationBinding {
        installation: Sha256Digest::from_bytes([1; 32]),
        user: crate::local_ipc::current_user()?,
        namespace: Incarnation::from_bytes([2; 16]),
    };
    let endpoint = EndpointDescriptor {
        schema: 1,
        installation: binding.installation,
        user: binding.user.clone(),
        namespace: binding.namespace,
        generation: 1,
        service_instance: instance,
        executable_sha256: Sha256Digest::from_bytes([4; 32]),
        url: LoopbackMcpUrl::new(port)?,
        state: EndpointState::Ready,
        predecessor_digest: None,
    };
    // Any bearer token is stripped unread; requests still send one to prove it.
    let token = format!("airk1.{}.{}", "0".repeat(32), "f".repeat(64));
    let checks = Arc::new(AtomicUsize::new(0));
    let checked = checks.clone();
    let validate: ValidateRequest = Arc::new(move |_| {
        checked.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {
            Ok(Arc::new(|| Ok(Arc::new(Echo) as Arc<dyn RemoteTools>))
                as AuthenticatedBackendFactory)
        })
    });
    let fenced = Arc::new(AtomicBool::new(false));
    let fence = fenced.clone();
    let native_gate = NativeCatalogAdmission::new(
        endpoint.service_instance,
        endpoint.namespace,
        CatalogRevision::INITIAL,
        1,
    )?;
    let gateway = Gateway::new(
        &endpoint,
        validate,
        NativeAdmission {
            peer_refused: Arc::new(|code, ms| eprintln!("TCP peer refused {code} in {ms} ms")),
            delivery_guard_factory: Arc::new(|_| Ok(Arc::new(PassDelivery))),
            closed: Arc::new(move || fence.load(Ordering::SeqCst)),
            gate: native_gate,
            admit: Arc::new(|| Ok(Arc::new(()))),
            connect,
            settle: Arc::new(|_| Ok(())),
        },
    )?;
    Ok(Fixture {
        _root: root,
        endpoint,
        gateway,
        token,
        checks,
        fenced,
    })
}
fn request(f: &Fixture, path: &str) -> Request<Full<Bytes>> {
    Request::builder()
        .method(http::Method::POST)
        .uri(path)
        .header("host", &f.gateway.0.authority)
        .header("authorization", format!("Bearer {}", f.token))
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from_static(b"{}")))
        .unwrap()
}
#[tokio::test]
async fn tokenless_tool_http_refuses_foreign_peer_and_cross_site() -> anyhow::Result<()> {
    use airk_endpoint::admin_contract::PeerProof;
    let f = fixture(57421)?;
    for (path, method) in [
        ("/mcp", "GET"),
        ("/api/v1/tools", "GET"),
        ("/api/v1/tools/search", "POST"),
    ] {
        for (peer, fetch_site, refusal_code) in [
            (PeerProof::OtherUser, None, Some("peer_refused")),
            (PeerProof::Unavailable, None, Some("peer_refused")),
            (
                PeerProof::SameUser,
                Some("cross-site"),
                Some("origin_refused"),
            ),
            (PeerProof::SameUser, None, None),
        ] {
            let mut request = request(&f, path);
            *request.method_mut() = method.parse()?;
            request.headers_mut().remove(http::header::AUTHORIZATION);
            request
                .extensions_mut()
                .insert(crate::admin_plane::ConnectionPeer::proven(peer));
            if let Some(fetch_site) = fetch_site {
                request
                    .headers_mut()
                    .insert("sec-fetch-site", http::HeaderValue::from_static(fetch_site));
            }
            let response = f.gateway.handle(request, CancellationToken::new()).await;
            println!(
                "{}",
                serde_json::json!({"route":path,"peer":peer,"fetch_site":fetch_site,"status":response.status().as_u16()})
            );
            assert_eq!(response.headers()["x-frame-options"], "DENY");
            assert_eq!(
                response.headers()["cross-origin-resource-policy"],
                "same-origin"
            );
            assert!(
                !response
                    .headers()
                    .contains_key("access-control-allow-origin")
            );
            if let Some(code) = refusal_code {
                assert_eq!(response.status(), StatusCode::FORBIDDEN);
                let body = response.into_body().collect().await?.to_bytes();
                assert_eq!(
                    serde_json::from_slice::<serde_json::Value>(&body)?["error"]["code"],
                    code
                );
            } else if path == "/mcp" {
                assert_ne!(response.status(), StatusCode::FORBIDDEN);
            } else {
                assert_eq!(response.status(), StatusCode::OK);
            }
        }
    }
    Ok(())
}

#[tokio::test]
async fn every_request_revalidates_native_admission_before_reusing_its_session_context()
-> anyhow::Result<()> {
    let f = fixture(57421)?;
    for _ in 0..2 {
        let response = f
            .gateway
            .handle(
                request(&f, "/api/v1/tools/search"),
                CancellationToken::new(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        let value: serde_json::Value =
            serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
        assert_eq!(value["structuredContent"]["future"]["retained"], true);
    }
    assert_eq!(f.checks.load(Ordering::SeqCst), 2);
    // U110: one cached service, the built-in local agent session.
    assert!(f.gateway.0.client.lock().unwrap().is_some());
    f.gateway.retire_context().await;
    assert!(f.gateway.0.client.lock().unwrap().is_none());
    f.gateway.close().await;
    Ok(())
}
#[tokio::test]
async fn hostile_headers_and_checkpoint_fence_are_bounded() -> anyhow::Result<()> {
    let f = fixture(57421)?;
    let mut hostile = request(&f, "/mcp");
    hostile
        .headers_mut()
        .insert("origin", "https://hostile.example".parse()?);
    assert_eq!(
        f.gateway
            .handle(hostile, CancellationToken::new())
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    let mut hostile = request(&f, "/mcp");
    hostile
        .headers_mut()
        .insert("host", "localhost:57421".parse()?);
    assert_eq!(
        f.gateway
            .handle(hostile, CancellationToken::new())
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(f.checks.load(Ordering::SeqCst), 0);
    f.fenced.store(true, Ordering::SeqCst);
    assert_eq!(
        f.gateway
            .handle(request(&f, "/mcp"), CancellationToken::new())
            .await
            .status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    let mut catalog = request(&f, "/api/v1/tools");
    *catalog.method_mut() = http::Method::GET;
    assert_eq!(
        f.gateway
            .handle(catalog, CancellationToken::new())
            .await
            .status(),
        StatusCode::OK
    );
    f.gateway.close().await;
    Ok(())
}
fn output(bytes: Bytes, budget: Arc<Semaphore>, limit: usize) -> OutputBody {
    OutputBody::new(
        Full::new(bytes).boxed(),
        budget,
        limit,
        ReadAttemptContext::new(
            Instant::now() + Duration::from_secs(125),
            CancellationToken::new(),
        ),
    )
}
#[tokio::test]
async fn output_byte_charge_follows_actual_network_clones_and_never_silently_truncates()
-> anyhow::Result<()> {
    let budget = Arc::new(Semaphore::new(10));
    let mut body = output(Bytes::from_static(b"123456"), budget.clone(), 10);
    let frame = body.frame().await.unwrap()?.into_data().unwrap();
    let cloned = frame.clone();
    assert_eq!(budget.available_permits(), 4);
    drop(body);
    drop(frame);
    assert_eq!(
        budget.available_permits(),
        4,
        "network clone retains full memory charge"
    );
    drop(cloned);
    assert_eq!(budget.available_permits(), 10);
    let mut oversized = output(Bytes::from_static(b"123456"), budget.clone(), 5);
    assert!(oversized.frame().await.unwrap().is_err());
    assert!(oversized.frame().await.is_none());
    let held = budget.clone().acquire_many_owned(10).await?;
    let mut saturated = output(Bytes::from_static(b"1"), budget.clone(), 10);
    assert!(
        saturated.frame().await.unwrap().is_err(),
        "aggregate saturation explicitly fails the stream without an output wait queue"
    );
    drop(held);
    let mut large = output(
        Bytes::from(vec![0; MAX_FRAME + 1]),
        Arc::new(Semaphore::new(OUTPUT_BYTES)),
        OUTPUT_BYTES,
    );
    assert!(large.frame().await.unwrap().is_err());
    Ok(())
}
#[tokio::test]
async fn real_loopback_http_gateway_serves_tokenless_canonical_json_and_drains()
-> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let foreign = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    let held = BoundEndpoint::bind(Some(foreign.local_addr()?.port()))?;
    let port = held.port()?;
    let f = fixture(port)?;
    let shutdown = CancellationToken::new();
    let stop = shutdown.clone();
    let gateway = f.gateway.clone();
    let task = tokio::spawn(async move { gateway.run(held, stop).await });
    // U110: four real plain-HTTP requests, two with a stale bearer header and
    // two with none; every one is served and no token is echoed.
    let mut requests = tokio::task::JoinSet::new();
    for attempt in 0..4 {
        let token = f.token.clone();
        let authorization = if attempt % 2 == 0 {
            format!("Authorization: Bearer {token}\r\n")
        } else {
            String::new()
        };
        requests.spawn(async move {
            let mut socket = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
            let wire = format!(
                "POST /api/v1/tools/search HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{authorization}Content-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            );
            socket.write_all(wire.as_bytes()).await?;
            let mut bytes = Vec::new();
            tokio::time::timeout(Duration::from_secs(5), socket.read_to_end(&mut bytes)).await??;
            let response = String::from_utf8(bytes)?;
            anyhow::ensure!(response.starts_with("HTTP/1.1 200"), "{response}");
            anyhow::ensure!(response.contains("\"retained\":true"));
            anyhow::ensure!(!response.contains(&token));
            Ok::<_, anyhow::Error>(())
        });
    }
    while let Some(result) = requests.join_next().await {
        result??;
    }
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(5), task).await???;
    Ok(())
}

#[tokio::test]
async fn accepted_peer_refuses_a_reset_before_http_starts() -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let client = TcpStream::connect(listener.local_addr()?).await?;
    let (socket, peer) = listener.accept().await?;
    let (socket, proof) = prepare_http_socket(socket, peer, |_, _| {})
        .await
        .expect("an idle live peer is ready for HTTP");
    assert_eq!(
        proof.proof(),
        airk_endpoint::admin_contract::PeerProof::SameUser
    );

    client.set_zero_linger()?;
    drop(client);
    // No bytes were sent. Wait for the reset to make the socket readable
    // without reading it or taking its pending error before the check.
    tokio::time::timeout(Duration::from_secs(2), socket.readable()).await??;
    assert!(socket.local_addr().is_ok());
    assert!(prepare_http_socket(socket, peer, |_, _| {}).await.is_none());
    Ok(())
}

/// The owner admits each accepted connection and knows when it is over. A
/// connection that it does not admit gets no answer.
#[tokio::test]
async fn a_connection_is_admitted_once_and_held_until_it_closes() -> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    struct Open(Arc<AtomicUsize>);
    impl Drop for Open {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let held = BoundEndpoint::bind(None)?;
    let port = held.port()?;
    let (open, ending) = (
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicBool::new(false)),
    );
    let (count, ends) = (open.clone(), ending.clone());
    let f = fixture_connecting(
        port,
        Incarnation::from_bytes([9; 16]),
        Arc::new(move || {
            anyhow::ensure!(!ends.load(Ordering::SeqCst), "service_ending");
            count.fetch_add(1, Ordering::SeqCst);
            Ok(Arc::new(Open(count.clone())))
        }),
    )?;
    let shutdown = CancellationToken::new();
    let stop = shutdown.clone();
    let gateway = f.gateway.clone();
    let server = tokio::spawn(async move { gateway.run(held, stop).await });
    let until = |wanted: usize| {
        let open = open.clone();
        tokio::time::timeout(Duration::from_secs(5), async move {
            while open.load(Ordering::SeqCst) != wanted {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
    };
    let connect = || tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port));
    let request = format!(
        "POST /api/v1/tools/search HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
    );
    let mut socket = connect().await?;
    until(1).await?;
    for _ in 0..2 {
        socket.write_all(request.as_bytes()).await?;
        let mut answer = [0; 12];
        socket.read_exact(&mut answer).await?;
        assert_eq!(&answer, b"HTTP/1.1 200");
        // The connection stays open after its answer, and is still counted.
        assert_eq!(open.load(Ordering::SeqCst), 1);
        let mut rest = vec![0; 64 * 1024];
        let _ = tokio::time::timeout(Duration::from_millis(200), socket.read(&mut rest)).await;
    }
    ending.store(true, Ordering::SeqCst);
    let mut late = connect().await?;
    let _ = late.write_all(request.as_bytes()).await;
    let mut answer = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(5), late.read_to_end(&mut answer)).await?;
    assert!(answer.is_empty(), "a connection after the end was served");
    drop(socket);
    until(0).await?;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(5), server).await???;
    Ok(())
}

#[tokio::test]
async fn browser_launch_and_rotation_cross_real_loopback() -> anyhow::Result<()> {
    use crate::admin_plane::AdminPlane;
    use airk_ipc::http_access::{self, LaunchReply};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn request(
        port: u16,
        method: &str,
        path: &str,
        headers: &str,
        body: &str,
    ) -> anyhow::Result<String> {
        let mut socket =
            tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        let wire = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{headers}Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        socket.write_all(wire.as_bytes()).await?;
        let mut bytes = Vec::new();
        tokio::time::timeout(Duration::from_secs(5), socket.read_to_end(&mut bytes)).await??;
        Ok(String::from_utf8(bytes)?)
    }

    let held = BoundEndpoint::bind(None)?;
    let port = held.port()?;
    let f = fixture(port)?;
    let root = f._root.path();
    crate::local_ipc::prepare_root(&root.join("http-1"))?;
    http_access::initialize(root, &f.endpoint)?;
    let key = http_access::load(root, &f.endpoint)?;
    f.gateway.set_admin(Arc::new(
        AdminPlane::new(
            Arc::new(|_| Box::pin(async { anyhow::bail!("unexpected dispatch") })),
            f.endpoint.service_instance,
        )
        .with_browser_access(root.to_owned(), f.endpoint.clone()),
    ));
    let shutdown = CancellationToken::new();
    let stop = shutdown.clone();
    let gateway = f.gateway.clone();
    let serve = tokio::spawn(async move { gateway.run(held, stop).await });

    let client = async {
        let bookmark = "/admin/manage/folders";
        let body = serde_json::json!({"target":bookmark}).to_string();
        let headers = format!("Origin: http://127.0.0.1:{port}\r\nX-AIRK-Request: 1\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\n");
        let launched = request(port, "POST", http_access::LAUNCH_PATH, &headers, &body).await?;
        anyhow::ensure!(launched.starts_with("HTTP/1.1 200"), "launch request refused");
        anyhow::ensure!(!launched.contains(&key), "secret was returned in launch response");
        let (_, reply) = launched.split_once("\r\n\r\n").context("launch response missing body")?;
        let LaunchReply { proof } = serde_json::from_str(reply)?;
        let entry = format!("{}?l={proof}", http_access::ENTER_PATH);
        let entered = request(port, "GET", &entry, "Sec-Fetch-Site: none\r\n", "").await?;
        anyhow::ensure!(entered.starts_with("HTTP/1.1 303"), "entry proof refused");
        anyhow::ensure!(entered.contains(&format!("\r\nlocation: {bookmark}\r\n")), "entry did not redirect to clean bookmark");
        anyhow::ensure!(!entered.contains(&key) && !entered.contains(&proof), "entry response disclosed a proof");
        let cookie = entered.lines().find_map(|line| line.strip_prefix("set-cookie: "))
            .and_then(|value| value.split_once(';')).context("cookie absent")?.0;
        let cookie = format!("Cookie: {cookie}\r\nSec-Fetch-Site: same-origin\r\n");
        let before_rotation = request(port, "GET", bookmark, &cookie, "").await?;
        anyhow::ensure!(before_rotation.starts_with("HTTP/1.1 200"), "cookie was refused");
        let replay = request(port, "GET", &entry, "", "").await?;
        anyhow::ensure!(replay.starts_with("HTTP/1.1 401"), "used proof was admitted");
        http_access::rotate(root, &f.endpoint)?;
        let after_rotation = request(port, "GET", bookmark, &cookie, "").await?;
        anyhow::ensure!(after_rotation.starts_with("HTTP/1.1 401"), "old cookie survived rotation");
        anyhow::ensure!(after_rotation.contains(">airk open admin<"), "locked page omitted its open command");
        println!("rotated_cookie: {}", after_rotation.lines().next().unwrap_or_default());
        Ok::<_, anyhow::Error>(())
    }.await;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(5), serve).await???;
    client
}

#[cfg(windows)]
#[tokio::test]
async fn admin_local_trust_holds_on_real_loopback() -> anyhow::Result<()> {
    use crate::admin_plane::AdminPlane;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let held = BoundEndpoint::bind(None)?;
    let port = held.port()?;
    let f = fixture(port)?;
    f.gateway.set_admin(Arc::new(AdminPlane::new(
        Arc::new(|_| {
            Box::pin(async { Ok(airk_core::service::ControlResponse::ClientErrorRecorded {}) })
        }),
        Incarnation::from_bytes([5; 16]),
    )));

    let shutdown = CancellationToken::new();
    let stop = shutdown.clone();
    let gateway = f.gateway.clone();
    let serve = tokio::spawn(async move { gateway.run(held, stop).await });
    let client = async {
        let authority = format!("localhost:{port}");
        let origin = format!("Origin: http://{authority}\r\n");
        let cross_alias = format!("Origin: http://127.0.0.1:{port}\r\n");
        let path = "/admin/api/v1/call/service.health";
        for (method, path, host, origin, status, expected) in [
            ("GET", "/admin/", authority.as_str(), "", "200", "/admin/assets/app."),
            ("POST", path, authority.as_str(), origin.as_str(), "200", "\"operation\":\"service.health\""),
            ("POST", path, authority.as_str(), cross_alias.as_str(), "403", "admin_origin_refused"),
            ("POST", path, authority.as_str(), "", "403", "admin_origin_refused"),
            ("POST", path, "other.invalid", origin.as_str(), "403", "admin_host_refused"),
        ] {
            let mut socket = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
            let (headers, body) = if method == "POST" {
                ("Content-Type: application/json\r\nContent-Length: 8\r\n", "\"health\"")
            } else {
                ("", "")
            };
            let wire = format!(
                "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{origin}{headers}X-AIRK-Request: 1\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\r\n{body}", crate::admin_plane::TEST_SECRET
            );
            socket.write_all(wire.as_bytes()).await?;
            let mut bytes = Vec::new();
            tokio::time::timeout(Duration::from_secs(5), socket.read_to_end(&mut bytes)).await??;
            let response = String::from_utf8(bytes)?;
            anyhow::ensure!(response.starts_with(&format!("HTTP/1.1 {status}")), "{response}");
            anyhow::ensure!(response.contains(expected), "{response}");
            anyhow::ensure!(!response.contains("set-cookie:"), "{response}");
        }
        Ok::<_, anyhow::Error>(())
    }
    .await;

    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(5), serve).await???;
    client
}

#[tokio::test]
async fn output_lifetime_cannot_extend_original_deadline_and_drop_cancels_only_that_request()
-> anyhow::Result<()> {
    let service = CancellationToken::new();
    let request = service.child_token();
    let context =
        ReadAttemptContext::new(Instant::now() - Duration::from_millis(1), request.clone());
    let mut body = OutputBody::new(
        Full::new(Bytes::from_static(b"delayed")).boxed(),
        Arc::new(Semaphore::new(32)),
        32,
        context,
    );
    assert!(body.frame().await.unwrap().is_err());
    assert!(request.is_cancelled());
    assert!(!service.is_cancelled());
    let request = service.child_token();
    let context = ReadAttemptContext::new(Instant::now() + Duration::from_secs(1), request.clone());
    drop(OutputBody::new(
        Full::new(Bytes::new()).boxed(),
        Arc::new(Semaphore::new(32)),
        32,
        context,
    ));
    assert!(request.is_cancelled());
    assert!(!service.is_cancelled());
    Ok(())
}

struct LifetimeProbe(Arc<AtomicUsize>);
impl Drop for LifetimeProbe {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// Local trust plan C (rewritten from the TLS-buffer version): the
/// production stack over plain TCP. A request bound past its deadline or
/// cancelled cannot put one more byte on the socket, and keeps admission
/// until the connection closes.
#[tokio::test]
async fn request_deadline_and_cancellation_fence_actual_bytes_until_close() -> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    for cancel in [false, true] {
        let f = fixture(57421)?;
        let delivery = ConnectionFence::new(f.gateway.0.native_gate.clone());
        let (server_socket, mut client) = tokio::io::duplex(65536);
        let bytes = Arc::new(AtomicUsize::new(0));
        // The production stack over plain TCP: Hyper writes into
        // `FlushTrackedIo`, every socket effect goes through `FencedIo`.
        let mut server = FlushTrackedIo {
            inner: FencedIo::new(
                CountWrites {
                    inner: server_socket,
                    bytes: bytes.clone(),
                },
                delivery.clone(),
            ),
            delivery: delivery.clone(),
        };
        let dropped = Arc::new(AtomicUsize::new(0));
        let canceled = CancellationToken::new();
        let context =
            ReadAttemptContext::new(Instant::now() + Duration::from_millis(40), canceled.clone())
                .with_lifetime_guard(Arc::new(LifetimeProbe(dropped.clone())));
        delivery.bind_request(context).await?;
        // Control: before the deadline the bound request's bytes reach the socket.
        server.write_all(b"head").await?;
        server.flush().await?;
        let mut head = [0u8; 4];
        tokio::time::timeout(Duration::from_secs(5), client.read_exact(&mut head)).await??;
        assert_eq!(&head, b"head");
        delivery.body_complete();
        let before = bytes.load(Ordering::SeqCst);
        if cancel {
            canceled.cancel();
        } else {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        // After the deadline or the cancellation no byte of the private
        // response reaches the socket, whether written or only flushed.
        assert!(server.write_all(b"private response").await.is_err());
        assert!(server.flush().await.is_err());
        assert_eq!(
            bytes.load(Ordering::SeqCst),
            before,
            "expired/canceled bytes escaped the request fence"
        );
        assert_eq!(
            dropped.load(Ordering::SeqCst),
            0,
            "an unflushed request still owns admission"
        );
        drop(server);
        assert_eq!(
            dropped.load(Ordering::SeqCst),
            1,
            "actual connection close releases delivery ownership"
        );
    }
    Ok(())
}

#[tokio::test]
async fn real_http_keeps_sequential_and_pipelined_requests_on_their_own_flush_boundary()
-> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let foreign = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    let held = BoundEndpoint::bind(Some(foreign.local_addr()?.port()))?;
    let port = held.port()?;
    let f = fixture(port)?;
    let stop = CancellationToken::new();
    let gateway = f.gateway.clone();
    let shutdown = stop.clone();
    let owner = tokio::spawn(async move { gateway.run(held, shutdown).await });
    let socket = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let (mut sender, connection) =
        hyper::client::conn::http1::handshake(TokioIo::new(socket)).await?;
    let client = tokio::spawn(connection);
    for _ in 0..3 {
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/tools/search")
            .header("host", format!("127.0.0.1:{port}"))
            .header("authorization", format!("Bearer {}", f.token))
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from_static(b"{}")))?;
        let response =
            tokio::time::timeout(Duration::from_secs(3), sender.send_request(request)).await??;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await?.to_bytes();
        assert!(String::from_utf8_lossy(&bytes).contains("\"retained\":true"));
    }
    drop(sender);
    tokio::time::timeout(Duration::from_secs(3), client).await???;
    let mut socket = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let wire = |close: bool| {
        format!(
            "POST /api/v1/tools/search HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n{}\r\n{{}}",
            f.token,
            if close { "Connection: close\r\n" } else { "" }
        )
    };
    socket
        .write_all(format!("{}{}", wire(false), wire(true)).as_bytes())
        .await?;
    let mut replies = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), socket.read_to_end(&mut replies)).await??;
    let replies = String::from_utf8(replies)?;
    assert_eq!(replies.matches("HTTP/1.1 200").count(), 2, "{replies}");
    assert_eq!(replies.matches("\"retained\":true").count(), 2, "{replies}");
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(5), owner).await???;
    Ok(())
}

#[tokio::test]
async fn real_http_scope_refusal_preserves_fresh_403_and_fences_old_unsent_evidence()
-> anyhow::Result<()> {
    use tokio::io::AsyncWriteExt;
    {
        let foreign = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
        let held = BoundEndpoint::bind(Some(foreign.local_addr()?.port()))?;
        let port = held.port()?;
        let mut f = fixture(port)?;
        let refuse = Arc::new(AtomicBool::new(false));
        let validation = refuse.clone();
        Arc::get_mut(&mut f.gateway.0).unwrap().validate = Arc::new(move |_context| {
            let validation = validation.clone();
            Box::pin(async move {
                anyhow::ensure!(
                    !validation.load(Ordering::SeqCst),
                    "native scope no longer valid"
                );
                Ok(Arc::new(|| Ok(Arc::new(Echo) as Arc<dyn RemoteTools>))
                    as AuthenticatedBackendFactory)
            })
        });
        let delivery = ConnectionFence::new(f.gateway.0.native_gate.clone());
        let bytes = Arc::new(AtomicUsize::new(0));
        let (old_socket, old_peer) = tokio::io::duplex(65536);
        // The old connection's production stack over plain TCP.
        let mut old_server = FlushTrackedIo {
            inner: FencedIo::new(
                CountWrites {
                    inner: old_socket,
                    bytes: bytes.clone(),
                },
                delivery.clone(),
            ),
            delivery: delivery.clone(),
        };
        // Use the actual native gateway dispatch to bind the old validated read
        // context, then hold its real result unsent before any socket write.
        let mut old_request = request(&f, "/api/v1/tools/search");
        old_request
            .extensions_mut()
            .insert(crate::admin_plane::ConnectionPeer::proven(
                airk_endpoint::admin_contract::PeerProof::SameUser,
            ));
        let response = f
            .gateway
            .handle_on_connection(old_request, CancellationToken::new(), delivery.clone())
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        let old_body = response.into_body().collect().await?.to_bytes();
        assert!(String::from_utf8_lossy(&old_body).contains("\"retained\":true"));
        // Keep a plain copy of the evidence; the production delivery wrapper
        // retains request admission until flush or transport close. Do not
        // retain a second application Bytes owner across factory shutdown.
        let old_evidence = old_body.to_vec();
        drop(old_body);
        let read_cell = Arc::downgrade(
            &f.gateway
                .0
                .client
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .read_delivery,
        );
        let before = bytes.load(Ordering::SeqCst);
        delivery.check()?;
        assert!(
            matches!(delivery.poll(|| Poll::Ready(Ok(()))), Poll::Ready(Ok(()))),
            "old buffered output must be deliverable before native scope retirement"
        );

        // Native validation fails without advancing the catalog: the
        // distinct read-context fence must do the retirement.
        refuse.store(true, Ordering::SeqCst);
        let stop = CancellationToken::new();
        let gateway = f.gateway.clone();
        let shutdown = stop.clone();
        let server = tokio::spawn(async move { gateway.run(held, shutdown).await });
        let fresh = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        // Hyper decodes HTTP framing (including chunked bodies) over the real
        // TCP socket; raw bytes after the headers are not necessarily JSON.
        let (mut sender, connection) =
            hyper::client::conn::http1::handshake(TokioIo::new(fresh)).await?;
        let client = tokio::spawn(connection);
        let mut req = request(&f, "/api/v1/tools/search");
        req.headers_mut().insert(
            http::header::CONNECTION,
            http::HeaderValue::from_static("close"),
        );
        let response = tokio::time::timeout(Duration::from_secs(5), sender.send_request(req))
            .await
            .context("scope-refusal fixture: fresh HTTP response headers deadline")??;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            response.headers()[http::header::CONTENT_TYPE],
            "application/json"
        );
        let refusal_body = tokio::time::timeout(
            Duration::from_secs(5),
            http_body_util::Limited::new(response.into_body(), 8192).collect(),
        )
        .await
        .context("scope-refusal fixture: fresh HTTP decoded body deadline")?
        .map_err(anyhow::Error::from_boxed)?
        .to_bytes();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&refusal_body)?,
            serde_json::json!({"schema":"airk.local-api-error/1","error":{"code":"native_grant_refused"}})
        );
        assert!(!String::from_utf8_lossy(&refusal_body).contains(&f.token));
        eprintln!(
            "scope-refusal fixture: decoded native HTTP403 body: {}",
            String::from_utf8_lossy(&refusal_body)
        );
        drop(sender);
        tokio::time::timeout(Duration::from_secs(5), client)
            .await
            .context("scope-refusal fixture: fresh Hyper client shutdown deadline")???;
        assert!(f.gateway.0.client.lock().unwrap().is_none());
        assert!(delivery.check().is_err());
        // The retired context's evidence cannot reach the socket: neither the
        // write nor the flush passes the fence.
        assert!(old_server.write_all(&old_evidence).await.is_err());
        assert!(old_server.flush().await.is_err());
        assert_eq!(
            bytes.load(Ordering::SeqCst),
            before,
            "retired read context emitted its evidence"
        );
        assert!(
            delivery
                .bind_read_context(ReadDeliveryCell::default())
                .is_err(),
            "old TCP cannot replace its retired read context"
        );
        drop(old_server);
        drop(old_peer);
        drop(delivery);
        assert!(
            read_cell.upgrade().is_none(),
            "closed sockets must release their retired context cell"
        );
        eprintln!("scope-refusal fixture: old unsent output fenced (bytes={before})");
        stop.cancel();
        tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .context("scope-refusal fixture: gateway owned shutdown deadline")???;
    }
    Ok(())
}

#[tokio::test]
async fn overlapping_request_wait_is_bounded_without_releasing_unflushed_admission()
-> anyhow::Result<()> {
    let f = fixture(57421)?;
    let delivery = ConnectionFence::new(f.gateway.0.native_gate.clone());
    let dropped = Arc::new(AtomicUsize::new(0));
    delivery
        .bind_request(
            ReadAttemptContext::new(
                Instant::now() + Duration::from_secs(1),
                CancellationToken::new(),
            )
            .with_lifetime_guard(Arc::new(LifetimeProbe(dropped.clone()))),
        )
        .await?;
    delivery.body_complete();
    assert_eq!(dropped.load(Ordering::SeqCst), 0);
    let next = ReadAttemptContext::new(
        Instant::now() + Duration::from_millis(10),
        CancellationToken::new(),
    );
    assert!(
        tokio::time::timeout(Duration::from_secs(1), delivery.bind_request(next))
            .await?
            .is_err()
    );
    assert_eq!(dropped.load(Ordering::SeqCst), 0);
    assert!(matches!(
        delivery.poll(|| Poll::Ready(Ok(()))),
        Poll::Ready(Err(_))
    ));
    delivery.close_requests();
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    Ok(())
}
#[tokio::test]
async fn post_checkpoint_guard_survives_handler_body_and_network_clones() -> anyhow::Result<()> {
    let dropped = Arc::new(AtomicUsize::new(0));
    let mut f = fixture(57421)?;
    let observed = dropped.clone();
    Arc::get_mut(&mut f.gateway.0).unwrap().admit =
        Arc::new(move || Ok(Arc::new(LifetimeProbe(observed.clone()))));
    let response = f
        .gateway
        .handle(
            request(&f, "/api/v1/tools/search"),
            CancellationToken::new(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    let bytes = body.frame().await.unwrap()?.into_data().unwrap();
    let cloned = bytes.clone();
    drop(body);
    drop(bytes);
    assert_eq!(
        dropped.load(Ordering::SeqCst),
        0,
        "actual network clone retains native checkpoint obligation"
    );
    drop(cloned);
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    let mut catalog = request(&f, "/api/v1/tools");
    *catalog.method_mut() = http::Method::GET;
    f.gateway
        .handle(catalog, CancellationToken::new())
        .await
        .into_body()
        .collect()
        .await?;
    assert_eq!(
        dropped.load(Ordering::SeqCst),
        1,
        "idle metadata GET owns no checkpoint read guard"
    );
    f.gateway.close().await;
    Ok(())
}
fn close_native(gate: &NativeCatalogAdmission, namespace: Incarnation) -> anyhow::Result<()> {
    use airk_core::{
        catalog_management::{CatalogOperation, CatalogRequest},
        service::RequestKey,
    };
    gate.close_request_admission(&CatalogRequest {
        caller: Incarnation::from_bytes([12; 16]),
        key: RequestKey {
            namespace,
            epoch: 1,
            nonce: Incarnation::from_bytes([13; 16]),
        },
        expected_catalog_revision: CatalogRevision::INITIAL,
        operation: CatalogOperation::DeleteProject {
            id: QueryProjectId::from_identity(Incarnation::from_bytes([5; 16])),
            expected_definition_revision: CatalogRevision::INITIAL,
            expected_scope_revision: CatalogRevision::INITIAL,
            expected_defaults_revision: CatalogRevision::INITIAL,
        },
    })?;
    Ok(())
}
#[tokio::test]
async fn a_save_advisory_cannot_write_under_a_retired_session_or_old_issue() -> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    for retired in [true, false] {
        let fixture = fixture(57421)?;
        let namespace = fixture.gateway.0.namespace;
        let gate = fixture.gateway.0.native_gate.clone();
        let delivery = ConnectionFence::new(gate.clone());
        delivery
            .bind_request(ReadAttemptContext::for_transport(CancellationToken::new()))
            .await?;
        let cell = ReadDeliveryCell::default();
        delivery.bind_read_context(cell.clone())?;
        let previous = delivery
            .gate
            .capture_current_issue(namespace, CatalogRevision::INITIAL)?;
        close_native(&gate, namespace)?;
        let pending = gate
            .save_advisory_ticket(namespace)?
            .context("pending save ticket")?;
        delivery.admit_save_advisory(if retired { pending } else { previous })?;
        if retired {
            cell.lock().unwrap().closed = true;
        }

        let (socket, mut peer) = tokio::io::duplex(64);
        let mut fenced = FencedIo::new(socket, delivery);
        let failure = fenced
            .write_all(b"fixture save advisory")
            .await
            .expect_err("a stale save advisory may not put any byte on the socket");
        assert_eq!(failure.kind(), std::io::ErrorKind::PermissionDenied);
        drop(fenced);
        let mut bytes = Vec::new();
        peer.read_to_end(&mut bytes).await?;
        assert!(bytes.is_empty(), "{bytes:?}");
    }
    Ok(())
}

struct PendingSocket<S> {
    inner: S,
    pending: Arc<tokio::sync::Notify>,
}
impl<S: AsyncRead + Unpin> AsyncRead for PendingSocket<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}
impl<S: AsyncWrite + Unpin> AsyncWrite for PendingSocket<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let result = Pin::new(&mut self.inner).poll_write(cx, bytes);
        if result.is_pending() {
            self.pending.notify_one();
        }
        result
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let result = Pin::new(&mut self.inner).poll_flush(cx);
        if result.is_pending() {
            self.pending.notify_one();
        }
        result
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
#[tokio::test]
async fn catalog_close_stops_actual_partial_socket_writes_and_buffered_flush() -> anyhow::Result<()>
{
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    for flush in [false, true] {
        let f = fixture(57421)?;
        let namespace = f.gateway.0.namespace;
        let delivery = ConnectionFence::new(f.gateway.0.native_gate.clone());
        delivery.capture(namespace)?;
        let (socket, mut peer) = tokio::io::duplex(4);
        let pending = Arc::new(tokio::sync::Notify::new());
        let writer = PendingSocket {
            inner: socket,
            pending: pending.clone(),
        };
        let fenced = delivery.clone();
        let task = tokio::spawn(async move {
            if flush {
                let buffered = tokio::io::BufWriter::with_capacity(32, writer);
                let mut io = FencedIo::new(buffered, fenced);
                io.write_all(b"abcdefgh").await?;
                io.flush().await
            } else {
                let mut io = FencedIo::new(writer, fenced);
                io.write_all(b"abcdefgh").await
            }
        });
        tokio::time::timeout(Duration::from_secs(2), pending.notified()).await?;
        close_native(&f.gateway.0.native_gate, namespace)?;
        let mut bytes = Vec::new();
        tokio::time::timeout(Duration::from_secs(2), peer.read_to_end(&mut bytes)).await??;
        assert_eq!(
            bytes, b"abcd",
            "only bytes written before the native close may reach the socket"
        );
        assert!(task.await?.is_err());
        assert!(
            delivery.capture(namespace).is_err(),
            "keepalive cannot capture a ticket while the native fence is pending"
        );
        f.gateway.close().await;
    }
    Ok(())
}

struct CountWrites {
    inner: tokio::io::DuplexStream,
    bytes: Arc<AtomicUsize>,
}
impl AsyncRead for CountWrites {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}
impl AsyncWrite for CountWrites {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let result = Pin::new(&mut self.inner).poll_write(cx, buf);
        if let Poll::Ready(Ok(count)) = result {
            self.bytes.fetch_add(count, Ordering::SeqCst);
        }
        result
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[tokio::test]
async fn async_scope_validation_cannot_cross_the_captured_delivery_fence() -> anyhow::Result<()> {
    let mut f = fixture(57421)?;
    let gate = f.gateway.0.native_gate.clone();
    let observed = gate.clone();
    let namespace = f.gateway.0.namespace;
    Arc::get_mut(&mut f.gateway.0).unwrap().validate = Arc::new(move |_| {
        let gate = observed.clone();
        Box::pin(async move {
            close_native(&gate, namespace)?;
            Ok(Arc::new(|| Ok(Arc::new(Echo) as Arc<dyn RemoteTools>))
                as AuthenticatedBackendFactory)
        })
    });
    let response = f
        .gateway
        .handle(
            request(&f, "/api/v1/tools/search"),
            CancellationToken::new(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: serde_json::Value =
        serde_json::from_slice(&response.into_body().collect().await?.to_bytes())?;
    assert_eq!(body["error"]["code"], "catalog_admission_pending");
    assert_eq!(body["error"]["retryable"], true);
    assert!(f.gateway.0.client.lock().unwrap().is_none());
    f.gateway.close().await;
    Ok(())
}

#[tokio::test]
async fn pending_save_has_one_mcp_response_and_authority_loss_retires_the_session()
-> anyhow::Result<()> {
    use serde_json::{Value, json};

    let held = BoundEndpoint::bind(None)?;
    let port = held.port()?;
    let mut f = fixture(port)?;
    let revoked = Arc::new(AtomicBool::new(false));
    let validation = revoked.clone();
    let state = Arc::get_mut(&mut f.gateway.0).context("fixture gateway already shared")?;
    state.sse_keep_alive_off = true;
    state.validate = Arc::new(move |_| {
        let validation = validation.clone();
        Box::pin(async move {
            anyhow::ensure!(!validation.load(Ordering::SeqCst), "catalog access ended");
            Ok(Arc::new(|| Ok(Arc::new(Echo) as Arc<dyn RemoteTools>))
                as AuthenticatedBackendFactory)
        })
    });
    let stop = CancellationToken::new();
    let shutdown = stop.clone();
    let gateway = f.gateway.clone();
    let server = tokio::spawn(async move { gateway.run(held, shutdown).await });
    let checked = tokio::time::timeout(Duration::from_secs(10), async {
        let socket = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        let (mut sender, connection) =
            hyper::client::conn::http1::handshake(TokioIo::new(socket)).await?;
        let connection = tokio::spawn(connection);
        let post = |body: Value, scope: &str, session: Option<&http::HeaderValue>| {
            let mut request = Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("host", &f.gateway.0.authority)
                .header("content-type", "application/json")
                .header("accept", "application/json, text/event-stream")
                .header("x-airk-scope", scope);
            if let Some(session) = session {
                request = request.header("mcp-session-id", session);
            }
            request.body(Full::new(Bytes::from(body.to_string())))
        };
        let initialized = sender
            .send_request(post(
                json!({
                    "jsonrpc":"2.0","id":1,"method":"initialize",
                    "params":{"protocolVersion":"2025-11-25","capabilities":{},
                    "clientInfo":{"name":"catalog-save-fixture","version":"1"}}
                }),
                "allowed",
                None,
            )?)
            .await?;
        assert_eq!(initialized.status(), StatusCode::OK);
        let session = initialized.headers()["mcp-session-id"].clone();
        initialized.into_body().collect().await?;
        let ready = sender
            .send_request(post(
                json!({
                    "jsonrpc":"2.0","method":"notifications/initialized"
                }),
                "allowed",
                Some(&session),
            )?)
            .await?;
        assert!(ready.status().is_success());
        ready.into_body().collect().await?;
        let cell = f
            .gateway
            .0
            .client
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .read_delivery
            .clone();
        close_native(&f.gateway.0.native_gate, f.gateway.0.namespace)?;
        let read = |scope| {
            post(
                json!({
                    "jsonrpc":"2.0","id":2,"method":"tools/call",
                    "params":{"name":"search","arguments":{"query":"fixture"}}
                }),
                scope,
                Some(&session),
            )
        };
        let mut bodies = Vec::new();
        for scope in ["allowed", "hidden", "missing"] {
            sender
                .ready()
                .await
                .with_context(|| format!("HTTP ready for {scope}"))?;
            let answer = sender
                .send_request(read(scope)?)
                .await
                .with_context(|| format!("save advisory for {scope}"))?;
            assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
            bodies.push(answer.into_body().collect().await?.to_bytes());
        }
        assert_eq!(bodies[0], bodies[1]);
        assert_eq!(bodies[0], bodies[2]);
        let reply: Value = serde_json::from_slice(&bodies[0])?;
        assert_eq!(reply["id"], 2);
        assert_eq!(
            reply["error"]["message"],
            "AIRK is saving a change to your folders or access. Try again in a few seconds."
        );
        assert_eq!(reply["error"]["data"]["code"], "catalog_admission_pending");
        assert_eq!(reply["error"]["data"]["retryable"], true);
        assert_eq!(reply["error"]["data"]["query_submitted"], false);
        assert!(Arc::ptr_eq(
            &cell,
            &f.gateway
                .0
                .client
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .read_delivery
        ));

        // Real authority loss still wins while the save ticket exists.
        revoked.store(true, Ordering::SeqCst);
        let new_socket =
            tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        let (mut fresh, new_connection) =
            hyper::client::conn::http1::handshake(TokioIo::new(new_socket)).await?;
        let new_connection = tokio::spawn(new_connection);
        fresh
            .ready()
            .await
            .context("new connection ready after revocation")?;
        let lost = fresh
            .send_request(read("allowed")?)
            .await
            .context("revoked response")?;
        assert_eq!(lost.status(), StatusCode::FORBIDDEN);
        let reply: Value = serde_json::from_slice(&lost.into_body().collect().await?.to_bytes())?;
        assert_eq!(reply["error"]["code"], "native_grant_refused");
        assert!(f.gateway.0.client.lock().unwrap().is_none());
        assert!(cell.lock().unwrap().check().is_err());
        drop(fresh);
        drop(sender);
        new_connection.await??;
        connection.await??;
        Ok::<_, anyhow::Error>(())
    })
    .await;
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(5), server).await???;
    checked?
}

#[tokio::test]
async fn a_native_fence_after_validation_cannot_be_undone_by_delayed_cache_insertion()
-> anyhow::Result<()> {
    for already_cached in [false, true] {
        let f = fixture(57421)?;
        if already_cached {
            let initial = f
                .gateway
                .handle(
                    request(&f, "/api/v1/tools/search"),
                    CancellationToken::new(),
                )
                .await;
            assert_eq!(initial.status(), StatusCode::OK);
            initial.into_body().collect().await?;
            assert!(f.gateway.0.client.lock().unwrap().is_some());
        }
        let namespace = f.gateway.0.namespace;
        let delivery = ConnectionFence::new(f.gateway.0.native_gate.clone());
        delivery.capture(namespace)?;
        let ticket = delivery.authenticated_ticket()?;
        let backend = (f.gateway.0.validate)(ReadAttemptContext::new(
            Instant::now() + Duration::from_secs(5),
            CancellationToken::new(),
        ))
        .await?;
        // This is the same pre-cache check passed by dispatch. Delay only cache
        // publication until a native fence has landed.
        delivery.check()?;
        close_native(&f.gateway.0.native_gate, namespace)?;
        let refused = match f
            .gateway
            .cache_validated_service(backend, &delivery, ticket)
        {
            Ok(_) => anyhow::bail!("a fenced validated request reached the cached context"),
            Err(refused) => refused,
        };
        assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body: serde_json::Value =
            serde_json::from_slice(&refused.into_body().collect().await?.to_bytes())?;
        assert_eq!(body["error"]["code"], "native_delivery_fenced");
        assert_eq!(
            f.gateway.0.client.lock().unwrap().is_some(),
            already_cached,
            "a refused insertion neither adds nor replaces the cached context"
        );
        f.gateway.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn the_local_session_survives_a_revision_move_on_the_same_connection() -> anyhow::Result<()> {
    let f = fixture(57421)?;
    let namespace = f.gateway.0.namespace;
    let opened = ConnectionFence::new(f.gateway.0.native_gate.clone());
    opened.capture(namespace)?;
    let before = opened.authenticated_ticket()?;
    let next = airk_core::index_catalog::CatalogRevision::INITIAL.next()?;
    f.gateway
        .0
        .native_gate
        .observe_catalog_commit(airk_core::index_catalog::CatalogRevision::INITIAL, next)?;
    // The same connection keeps checking, capturing and delivering, now
    // under the current issue.
    opened.check()?;
    opened.capture(namespace)?;
    let after = opened.authenticated_ticket()?;
    assert_ne!(before, after);
    let delivered = opened.poll(|| Poll::Ready(Ok(7usize)));
    assert!(matches!(delivered, Poll::Ready(Ok(7))));
    // A connection captured for one namespace cannot switch to another.
    assert!(opened.capture(Incarnation::from_bytes([77; 16])).is_err());
    Ok(())
}

/// Local trust plan C (rewritten from the TLS-buffer version): a policy
/// change after the result was computed, before the actual socket poll,
/// refuses the write itself, so no byte of the result reaches the socket.
#[tokio::test]
async fn native_policy_fences_unsent_bytes_at_actual_write_poll() -> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    for prefix in [false, true] {
        let f = fixture(57427)?;
        let delivery = ConnectionFence::new(f.gateway.0.native_gate.clone());
        let (socket, mut client) = tokio::io::duplex(65536);
        let bytes = Arc::new(AtomicUsize::new(0));
        let policy = Arc::new(Mutex::new(1u64));
        let armed = Arc::new(AtomicBool::new(false));
        let mut server = FlushTrackedIo {
            inner: FencedIo::new(
                PolicyIo {
                    inner: CountWrites {
                        inner: socket,
                        bytes: bytes.clone(),
                    },
                    policy: policy.clone(),
                    armed: armed.clone(),
                },
                delivery.clone(),
            ),
            delivery: delivery.clone(),
        };
        let context = ReadAttemptContext::new(
            Instant::now() + Duration::from_secs(30),
            CancellationToken::new(),
        );
        let polls = Arc::new(AtomicUsize::new(0));
        context.retain_delivery_guard(Arc::new(PolicyDelivery {
            current: policy.clone(),
            expected: 1,
            polls: polls.clone(),
        }))?;
        delivery.bind_request(context).await?;
        armed.store(true, Ordering::SeqCst);
        if prefix {
            server.write_all(b"part").await?;
            server.flush().await?;
            let mut observed = [0; 4];
            tokio::time::timeout(Duration::from_secs(5), client.read_exact(&mut observed))
                .await??;
            assert_eq!(&observed, b"part");
        }
        let before = bytes.load(Ordering::SeqCst);
        let polls_before = polls.load(Ordering::SeqCst);
        *policy.lock().unwrap() = 2; // disable/profile switch after computation, before actual socket poll
        let failed = tokio::time::timeout(Duration::from_secs(5), async {
            server.write_all(b"buffered mixed NN result").await?;
            server.flush().await
        })
        .await?;
        assert!(
            failed.is_err(),
            "revoked output must refuse (prefix={prefix})"
        );
        assert!(
            polls.load(Ordering::SeqCst) > polls_before,
            "the write must actually attempt the guarded socket effect"
        );
        assert_eq!(
            bytes.load(Ordering::SeqCst),
            before,
            "revoked bytes reached actual socket"
        );
        f.gateway.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn http_delivery_diagnostics_follow_only_the_complete_flush() -> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let f = fixture(57428)?;
    let delivery = ConnectionFence::new(f.gateway.0.native_gate.clone());
    let (server, mut client) = tokio::io::duplex(128);
    let mut io = FlushTrackedIo {
        inner: server,
        delivery: delivery.clone(),
    };
    let context = ReadAttemptContext::for_transport(CancellationToken::new());
    let (enqueued, mut observed) = tokio::sync::oneshot::channel();
    context.defer_delivery_diagnostic(move || {
        let _ = enqueued.send(());
    });
    delivery.bind_request(context).await?;

    io.write_all(b"partial").await?;
    io.flush().await?;
    assert_eq!(
        observed.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    );
    io.write_all(b"reply").await?;
    delivery.body_complete();
    assert_eq!(
        observed.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Empty)
    );
    io.flush().await?;
    observed.try_recv()?;
    let mut bytes = [0; 12];
    client.read_exact(&mut bytes).await?;
    assert_eq!(&bytes, b"partialreply");
    Ok(())
}

#[tokio::test]
async fn policy_lock_covers_actual_http_effect_and_rechecks_after_partial_write()
-> anyhow::Result<()> {
    let f = fixture(57428)?;
    let delivery = ConnectionFence::new(f.gateway.0.native_gate.clone());
    let policy = Arc::new(Mutex::new(1u64));
    let context = ReadAttemptContext::new(
        Instant::now() + Duration::from_secs(30),
        CancellationToken::new(),
    );
    context.retain_delivery_guard(Arc::new(PolicyDelivery {
        current: policy.clone(),
        expected: 1,
        polls: Arc::new(AtomicUsize::new(0)),
    }))?;
    delivery.bind_request(context).await?;
    let mut output = Vec::new();
    let result = delivery.poll(|| {
        assert!(
            policy.try_lock().is_err(),
            "policy ownership was dropped before the actual IO effect"
        );
        output.extend_from_slice(b"part");
        Poll::Ready(Ok(4usize))
    });
    assert!(matches!(result, Poll::Ready(Ok(4))));
    *policy.lock().unwrap() = 2;
    let result = delivery.poll(|| {
        output.extend_from_slice(b"stale fallback");
        Poll::Ready(Ok(14usize))
    });
    assert!(matches!(result, Poll::Ready(Err(_))));
    assert_eq!(output, b"part");
    f.gateway.close().await;
    Ok(())
}

struct NativeSourceGuard {
    gate: NativeCatalogAdmission,
    ticket: IssueTicket,
    policy: Arc<Mutex<u64>>,
    calls: Arc<AtomicUsize>,
    cancel_at_cut: Option<CancellationToken>,
    expire_at_cut: Option<Arc<AtomicBool>>,
}
impl airk_mcp::read_attempt::ReadSourceDeliveryGuard for NativeSourceGuard {
    fn kind(&self) -> airk_mcp::read_attempt::ReadSourceGuardKind {
        airk_mcp::read_attempt::ReadSourceGuardKind::Selection
    }
    fn identity(&self) -> Sha256Digest {
        Sha256Digest::from_bytes([3; 32])
    }
    fn check(&self) -> std::io::Result<()> {
        self.gate
            .check_issue(self.ticket)
            .map_err(|_| std::io::Error::other("native source fenced"))
    }
    fn poll(
        &self,
        effect: &mut dyn FnMut() -> Poll<std::io::Result<usize>>,
    ) -> Poll<std::io::Result<usize>> {
        assert!(
            self.policy.try_lock().is_err(),
            "native source gate entered outside Store policy ownership"
        );
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some(cancel) = &self.cancel_at_cut {
            cancel.cancel();
        }
        if let Some(live) = &self.expire_at_cut {
            live.store(false, Ordering::SeqCst);
        }
        self.gate
            .with_issue(self.ticket, effect)
            .unwrap_or_else(|_| Poll::Ready(Err(std::io::Error::other("native source fenced"))))
    }
}
#[tokio::test]
async fn native_source_delivery_is_nested_once_inside_policy_and_credential_cuts()
-> anyhow::Result<()> {
    let f = fixture(57429)?;
    let delivery = ConnectionFence::new(f.gateway.0.native_gate.clone());
    let ticket = f
        .gateway
        .0
        .native_gate
        .capture_current_issue(Incarnation::from_bytes([2; 16]), CatalogRevision::INITIAL)?;
    *delivery.ticket.lock().unwrap() = Some(ticket);
    let policy = Arc::new(Mutex::new(1u64));
    let calls = Arc::new(AtomicUsize::new(0));
    let context = ReadAttemptContext::new(
        Instant::now() + Duration::from_secs(30),
        CancellationToken::new(),
    );
    context.retain_delivery_guard(Arc::new(PolicyDelivery {
        current: policy.clone(),
        expected: 1,
        polls: Arc::new(AtomicUsize::new(0)),
    }))?;
    context.retain_source_delivery_guard(Arc::new(NativeSourceGuard {
        gate: f.gateway.0.native_gate.clone(),
        ticket,
        policy: policy.clone(),
        calls: calls.clone(),
        cancel_at_cut: None,
        expire_at_cut: None,
    }))?;
    delivery.bind_request(context).await?;
    let mut bytes = Vec::new();
    assert!(matches!(
        delivery.poll(|| {
            bytes.extend_from_slice(b"first");
            Poll::Ready(Ok(5usize))
        }),
        Poll::Ready(Ok(5))
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    *policy.lock().unwrap() = 2;
    assert!(matches!(
        delivery.poll(|| {
            bytes.extend_from_slice(b"revoked");
            Poll::Ready(Ok(7usize))
        }),
        Poll::Ready(Err(_))
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(bytes, b"first");
    f.gateway.close().await;
    Ok(())
}

#[tokio::test]
async fn cancellation_after_outer_policy_check_refuses_actual_http_write_cut() -> anyhow::Result<()>
{
    let f = fixture(57430)?;
    let delivery = ConnectionFence::new(f.gateway.0.native_gate.clone());
    let ticket = f
        .gateway
        .0
        .native_gate
        .capture_current_issue(Incarnation::from_bytes([2; 16]), CatalogRevision::INITIAL)?;
    *delivery.ticket.lock().unwrap() = Some(ticket);
    let policy = Arc::new(Mutex::new(1u64));
    let calls = Arc::new(AtomicUsize::new(0));
    let canceled = CancellationToken::new();
    let context =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(30), canceled.clone());
    context.retain_delivery_guard(Arc::new(PolicyDelivery {
        current: policy.clone(),
        expected: 1,
        polls: Arc::new(AtomicUsize::new(0)),
    }))?;
    context.retain_source_delivery_guard(Arc::new(NativeSourceGuard {
        gate: f.gateway.0.native_gate.clone(),
        ticket,
        policy,
        calls: calls.clone(),
        cancel_at_cut: Some(canceled),
        expire_at_cut: None,
    }))?;
    delivery.bind_request(context).await?;
    let writes = AtomicUsize::new(0);
    let result = delivery.poll(|| {
        writes.fetch_add(1, Ordering::SeqCst);
        Poll::Ready(Ok(1usize))
    });
    assert!(matches!(result, Poll::Ready(Err(_))));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    f.gateway.close().await;
    Ok(())
}

struct CutDeadlineGuard {
    policy: Arc<Mutex<u64>>,
    live: Arc<AtomicBool>,
}
impl airk_mcp::read_attempt::ReadDeliveryGuard for CutDeadlineGuard {
    fn bindings_digest(&self) -> Sha256Digest {
        Sha256Digest::from_bytes([4; 32])
    }
    fn check_live(&self) -> std::io::Result<()> {
        if self.live.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "injected original narrowed deadline expired",
            ))
        }
    }
    fn poll(
        &self,
        effect: &mut dyn FnMut() -> Poll<std::io::Result<usize>>,
    ) -> Poll<std::io::Result<usize>> {
        let _policy = self.policy.lock().unwrap();
        if let Err(error) = self.check_live() {
            return Poll::Ready(Err(error));
        }
        effect()
    }
}
#[tokio::test]
async fn narrowed_deadline_expiring_inside_source_gate_refuses_actual_http_cut()
-> anyhow::Result<()> {
    let f = fixture(57431)?;
    let delivery = ConnectionFence::new(f.gateway.0.native_gate.clone());
    let ticket = f
        .gateway
        .0
        .native_gate
        .capture_current_issue(Incarnation::from_bytes([2; 16]), CatalogRevision::INITIAL)?;
    *delivery.ticket.lock().unwrap() = Some(ticket);
    let policy = Arc::new(Mutex::new(1u64));
    let calls = Arc::new(AtomicUsize::new(0));
    let live = Arc::new(AtomicBool::new(true));
    let context = ReadAttemptContext::new(
        Instant::now() + Duration::from_secs(30),
        CancellationToken::new(),
    );
    context.retain_delivery_guard(Arc::new(CutDeadlineGuard {
        policy: policy.clone(),
        live: live.clone(),
    }))?;
    context.retain_source_delivery_guard(Arc::new(NativeSourceGuard {
        gate: f.gateway.0.native_gate.clone(),
        ticket,
        policy,
        calls: calls.clone(),
        cancel_at_cut: None,
        expire_at_cut: Some(live),
    }))?;
    delivery.bind_request(context).await?;
    let writes = AtomicUsize::new(0);
    assert!(matches!(
        delivery.poll(|| {
            writes.fetch_add(1, Ordering::SeqCst);
            Poll::Ready(Ok(1usize))
        }),
        Poll::Ready(Err(_))
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    f.gateway.close().await;
    Ok(())
}

#[tokio::test]
async fn open_mcp_caller_can_repeat_a_read_after_a_delayed_busy_reply() -> anyhow::Result<()> {
    use crate::http_backend::agent_factory;
    use serde_json::{Value, json};
    use tokio::sync::Notify;

    let held = BoundEndpoint::bind(None)?;
    let port = held.port()?;
    let mut f = fixture(port)?;
    let calls = Arc::new(AtomicUsize::new(0));
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let busy = json!({"code":"evidence_unavailable","message":"AIRK is already handling other work.",
        "retryable":true,"retry_after_ms":100});
    let refusal = json!({"error": busy});
    let reader: crate::http_backend::AgentReader = Arc::new({
        let (calls, entered, release) = (calls.clone(), entered.clone(), release.clone());
        move |read| {
            let (calls, entered, release) = (calls.clone(), entered.clone(), release.clone());
            let refusal = refusal.clone();
            Box::pin(async move {
                assert_eq!(read.tool, "search");
                let selected = read.context.agent_selection();
                assert_eq!(selected.scope.as_deref(), Some("Fixture index"));
                assert!(selected.workspaces.is_empty());
                assert_eq!(
                    Value::Object(read.arguments),
                    json!({"query":"fixture symbol"})
                );
                if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    entered.notify_one();
                    release.notified().await;
                    return Ok(
                        json!({"content":[{"type":"text","text":refusal.to_string()}],
                        "structuredContent":refusal,"isError":true}),
                    );
                }
                Ok(airk_mcp::unified::success(
                    json!({"answer":"retained result"}),
                ))
            })
        }
    });
    let state = Arc::get_mut(&mut f.gateway.0).context("fixture gateway already shared")?;
    state.sse_keep_alive_off = true;
    state.validate = Arc::new(move |_| {
        let reader = reader.clone();
        Box::pin(async move { Ok(agent_factory(reader)) })
    });
    let stop = CancellationToken::new();
    let gateway = f.gateway.clone();
    let shutdown = stop.clone();
    let server = tokio::spawn(async move { gateway.run(held, shutdown).await });
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let client = tokio::time::timeout_at(deadline, async {
        let socket = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(socket)).await?;
        let connection = tokio::spawn(connection);
        let post = |body: Value, session: Option<&http::HeaderValue>| {
            let mut request = Request::builder()
                .method(http::Method::POST)
                .uri("/mcp")
                .header("host", &f.gateway.0.authority)
                .header("content-type", "application/json")
                .header("accept", "application/json, text/event-stream")
                .header("x-airk-scope", "Fixture index");
            if let Some(session) = session {
                request = request.header("mcp-session-id", session);
            }
            request.body(Full::new(Bytes::from(body.to_string())))
        };
        let initialized = sender.send_request(post(json!({
            "jsonrpc":"2.0","id":1,"method":"initialize","params":{
                "protocolVersion":"2025-11-25","capabilities":{},
                "clientInfo":{"name":"open-busy-fixture","version":"1"}
            }
        }), None)?).await?;
        assert_eq!(initialized.status(), StatusCode::OK);
        let session = initialized.headers()["mcp-session-id"].clone();
        initialized.into_body().collect().await?;
        let ready = sender.send_request(post(
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            Some(&session),
        )?).await?;
        assert!(ready.status().is_success());
        ready.into_body().collect().await?;
        let read = |id| post(json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":"search","arguments":{"query":"fixture symbol"}}}), Some(&session));
        async fn result(answer: Response<Incoming>, id: u64) -> anyhow::Result<Value> {
            assert_eq!(answer.status(), StatusCode::OK);
            let bytes = answer.into_body().collect().await?.to_bytes();
            let data = std::str::from_utf8(&bytes)?.lines()
                .find_map(|line| line.strip_prefix("data:")).context("MCP event missing")?;
            let message: Value = serde_json::from_str(data.trim())?;
            assert_eq!(message["id"], id);
            Ok(message["result"].clone())
        }
        let first = {
            let first = sender.send_request(read(2)?);
            tokio::pin!(first);
            tokio::select! {
                result = &mut first => panic!("read answered before the registry was released: {result:?}"),
                () = entered.notified() => {}
            }
            assert_eq!(calls.load(Ordering::SeqCst), 1);
            release.notify_one();
            result(first.await?, 2).await?
        };
        let problem = &first["structuredContent"]["error"];
        assert_eq!(first["isError"], true);
        assert_eq!(problem, &busy);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let eligible = tokio::time::Instant::now() + Duration::from_millis(100);
        assert!(eligible < deadline);
        tokio::time::sleep_until(eligible).await;
        let second = result(sender.send_request(read(3)?).await?, 3).await?;
        assert_eq!(second["isError"], false);
        assert_eq!(second["structuredContent"], json!({"answer":"retained result"}));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        drop(sender);
        connection.await??;
        Ok::<_, anyhow::Error>(())
    }).await;
    release.notify_one();
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(5), server).await???;
    client?
}

/// Exercise the tokenless gateway and the agent adapter. The fixture supplies
/// only the Help of the service and has no projects or sources.
#[tokio::test]
async fn workbench_help_resolves_a_frozen_guide_without_project_on_mcp() -> anyhow::Result<()> {
    use crate::http_backend::agent_factory;
    use serde_json::{Value, json};

    let expected: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/split/workbench_help/no-project.json"
    ))?;
    let mut f = fixture(57441)?;
    let state = Arc::get_mut(&mut f.gateway.0).context("fixture gateway already shared")?;
    state.sse_keep_alive_off = true;
    state.validate = Arc::new(|_| {
        Box::pin(async {
            Ok(agent_factory(Arc::new(|read| {
                Box::pin(async move {
                    assert_eq!(read.tool, "airk_help");
                    assert_eq!(*read.context.agent_selection(), Default::default());
                    Ok(airk_mcp::help::agent_answer(read.arguments).result)
                })
            })))
        })
    });
    let post = |body: Value, session: Option<&http::HeaderValue>| {
        let mut request = Request::builder()
            .method(http::Method::POST)
            .uri("/mcp")
            .header("host", &f.gateway.0.authority)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream");
        if let Some(session) = session {
            request = request.header("mcp-session-id", session);
        }
        f.gateway.handle(
            request
                .body(Full::new(Bytes::from(body.to_string())))
                .unwrap(),
            CancellationToken::new(),
        )
    };
    let initialized = post(
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"workbench-help-fixture","version":"1"}
        }}),
        None,
    )
    .await;
    assert_eq!(initialized.status(), StatusCode::OK);
    let session = initialized.headers()["mcp-session-id"].clone();
    initialized.into_body().collect().await?;
    let ready = post(
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        Some(&session),
    )
    .await;
    assert!(ready.status().is_success());
    ready.into_body().collect().await?;
    let read = |id, arguments| {
        let request = post(
            json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{
                "name":"airk_help","arguments":arguments
            }}),
            Some(&session),
        );
        async move {
            let response = request.await;
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = response.into_body().collect().await?.to_bytes();
            let data = std::str::from_utf8(&bytes)?
                .lines()
                .find_map(|line| line.strip_prefix("data:"))
                .context("MCP response event missing")?;
            let message: Value = serde_json::from_str(data.trim())?;
            assert_eq!(message["id"], id);
            let result = &message["result"];
            assert_ne!(result["isError"], true, "{message}");
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap())
                .map_err(anyhow::Error::from)
        }
    };
    let ranked: Value = read(2, json!({"question": expected["question"]})).await?;
    let selected = ranked["documents"]
        .as_array()
        .unwrap()
        .iter()
        .take(3)
        .find(|row| row["id"] == expected["topic"])
        .context("frozen no-project guide in top three")?;
    let guide: Value = read(3, json!({"topic": selected["id"]})).await?;
    assert_eq!(guide["topic"], expected["topic"]);
    assert_eq!(guide["version"], ranked["version"]);
    let body = guide["content"].as_str().unwrap();
    assert_eq!(body, selected["text"].as_str().unwrap());
    let heading = format!("### {}", expected["heading"].as_str().unwrap());
    assert!(body.lines().any(|line| line == heading));
    assert!(
        body.lines()
            .any(|line| Some(line) == expected["success"].as_str())
    );
    f.gateway.close().await;
    Ok(())
}

/// A read accepts a progress token and returns its full result without
/// progress notifications.
#[tokio::test(start_paused = true)]
async fn mcp_completes_a_read_with_a_progress_token() -> anyhow::Result<()> {
    let mut f = fixture(57441)?;
    Arc::get_mut(&mut f.gateway.0)
        .context("the fixture gateway is not shared yet")?
        .sse_keep_alive_off = true;
    let post = |body: serde_json::Value, session: Option<&http::HeaderValue>| {
        let mut builder = Request::builder()
            .method(http::Method::POST)
            .uri("/mcp")
            .header("host", &f.gateway.0.authority)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream");
        if let Some(session) = session {
            builder = builder.header("mcp-session-id", session);
        }
        builder
            .body(Full::new(Bytes::from(body.to_string())))
            .unwrap()
    };
    let response = f
        .gateway
        .handle(
            post(
                serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"claude-code","version":"2.1.330"}}}),
                None,
            ),
            CancellationToken::new(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let session = response.headers()["mcp-session-id"].clone();
    response.into_body().collect().await?;
    let ready = f
        .gateway
        .handle(
            post(
                serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                Some(&session),
            ),
            CancellationToken::new(),
        )
        .await;
    assert!(ready.status().is_success());
    ready.into_body().collect().await?;
    let started = tokio::time::Instant::now();
    let response = f
        .gateway
        .handle(
            post(
                serde_json::json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"airk_find_code","arguments":{"hold_seconds":2},"_meta":{"progressToken":"gateway-3"}}}),
                Some(&session),
            ),
            CancellationToken::new(),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response.headers()[http::header::CONTENT_TYPE]
            .to_str()?
            .starts_with("text/event-stream")
    );
    let bytes = tokio::time::timeout(Duration::from_secs(60), response.into_body().collect())
        .await?
        .map_err(|error| anyhow::anyhow!("{error}"))?
        .to_bytes();
    let text = std::str::from_utf8(&bytes)?;
    assert!(started.elapsed() >= Duration::from_secs(2));
    let data = text
        .lines()
        .find_map(|line| line.strip_prefix("data:"))
        .context("offered read SSE result")?;
    let result: serde_json::Value = serde_json::from_str(data)?;
    assert_eq!(
        result,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "result": {
                "content": [],
                "structuredContent": {
                    "tool": "airk_find_code",
                    "args": {"hold_seconds": 2, "response_mode": "terse"},
                    "future": {"retained": true}
                },
                "isError": false
            }
        })
    );
    assert!(!text.contains("notifications/progress"), "{text}");
    f.gateway.close().await;
    Ok(())
}

/// The 15 s header read timeout also bounds an idle keep-alive connection:
/// after one complete exchange the server keeps the connection open while
/// it is briefly idle and closes it once 15 s pass without a request head.
/// A client that holds one connection must replace it after that idle
/// interval instead of reusing the closed socket.
#[tokio::test(start_paused = true)]
async fn idle_keep_alive_connection_closes_after_the_header_read_timeout() -> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let f = fixture(57442)?;
    let (socket, mut client) = tokio::io::duplex(65536);
    let server = tokio::spawn(f.gateway.clone().serve_accepted(socket, None));
    let request = format!(
        "GET /not-a-route HTTP/1.1\r\nhost: {}\r\n\r\n",
        f.gateway.0.authority
    );
    client.write_all(request.as_bytes()).await?;
    // Read the complete first response; a short quiet read marks its end.
    let mut response = Vec::new();
    let mut chunk = [0u8; 4096];
    while let Ok(read) =
        tokio::time::timeout(Duration::from_millis(100), client.read(&mut chunk)).await
    {
        let read = read?;
        anyhow::ensure!(read > 0, "connection closed before the response completed");
        response.extend_from_slice(&chunk[..read]);
    }
    let head = String::from_utf8_lossy(&response);
    assert!(head.starts_with("HTTP/1.1 "), "{head}");
    assert!(
        !head.to_ascii_lowercase().contains("connection: close"),
        "{head}"
    );
    // Still open well inside the idle bound.
    assert!(
        tokio::time::timeout(Duration::from_secs(14), client.read(&mut chunk))
            .await
            .is_err(),
        "the idle connection closed before the header read timeout"
    );
    // Closed once the bound passes without a new request head.
    let closed = tokio::time::timeout(Duration::from_secs(2), client.read(&mut chunk)).await??;
    assert_eq!(closed, 0, "the idle connection stayed open past 15 s");
    tokio::time::timeout(Duration::from_secs(1), server).await??;
    f.gateway.close().await;
    Ok(())
}
