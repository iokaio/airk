// SPDX-License-Identifier: Apache-2.0
//! The counts of agent calls over a real loopback listener: a signed-in browser
//! reads them, and no agent route or credential of the listener does.
use super::{browser_evidence::Browser, *};
use crate::admin_plane::AdminPlane;
use airk_ipc::http_access;
use serde_json::json;

const READ: &str = "/admin/api/v1/call/usage.read";

#[tokio::test]
async fn only_the_signed_in_browser_reads_the_counts() -> anyhow::Result<()> {
    let held = BoundEndpoint::bind(None)?;
    let port = held.port()?;
    let f = fixture(port)?;
    let root = f._root.path();
    crate::local_ipc::prepare_root(&root.join("http-1"))?;
    http_access::initialize(root, &f.endpoint)?;
    let token = http_access::load(root, &f.endpoint)?;
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = asked.clone();
    f.gateway.set_admin(Arc::new(
        AdminPlane::new(
            Arc::new(|_| Box::pin(async { anyhow::bail!("unexpected native dispatch") })),
            f.endpoint.service_instance,
        )
        .with_browser_access(root.to_owned(), f.endpoint.clone())
        .with_agent_usage(Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {
                Ok(serde_json::from_value(json!({
                    "first_day": "2026-12-21", "last_day": "2026-12-21",
                    "incomplete": null, "tools": [], "periods": []
                }))
                .unwrap())
            })
        })),
    ));
    let shutdown = CancellationToken::new();
    let (stop, gateway) = (shutdown.clone(), f.gateway.clone());
    let serve = tokio::spawn(async move { gateway.run(held, stop).await });

    let journey = async {
        let stranger = Browser { port, cookie: None };
        let mut browser = Browser { port, cookie: None };
        browser
            .sign_in(&token, json!({"base": null, "search": null}))
            .await?;
        let secret: http::HeaderValue = format!("Bearer {token}").parse()?;
        let program = |path: &str, body: &serde_json::Value| -> anyhow::Result<_> {
            let mut request = stranger.request("POST", path, body);
            let headers = request.headers_mut();
            for name in ["origin", "sec-fetch-site", "x-airk-request"] {
                headers.remove(name);
            }
            headers.insert(http::header::AUTHORIZATION, secret.clone());
            headers.insert(
                http::header::ACCEPT,
                "application/json, text/event-stream".parse()?,
            );
            Ok(request)
        };
        let empty = json!({});
        // The page's own address, without a session and with the bearer.
        let (status, _) = stranger
            .text(stranger.request("POST", READ, &empty))
            .await?;
        assert_eq!(status, 401);
        let mut bearer = stranger.request("POST", READ, &empty);
        bearer
            .headers_mut()
            .insert(http::header::AUTHORIZATION, secret.clone());
        assert_eq!(stranger.text(bearer).await?.0, 401);
        // Every other address of the listener, for a program and for the page.
        for name in ["usage.read", "usage_read", "agent_usage", "AgentUsage"] {
            let call = json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": name, "arguments": {}}
            });
            for (path, body) in [
                ("/mcp".to_owned(), &call),
                (format!("/api/v1/{name}"), &empty),
                (format!("/api/v1/tools/{name}"), &empty),
                (
                    format!(
                        "/admin/api/v1/spaces/prj_01010101010101010101010101010101/call/{name}"
                    ),
                    &empty,
                ),
            ] {
                let (status, reply) = stranger.text(program(&path, body)?).await?;
                assert!(!reply.contains("periods"), "{path} {status}: {reply}");
                let page = browser.request("POST", &path, body);
                let (status, reply) = browser.text(page).await?;
                assert!(!reply.contains("periods"), "{path} {status}: {reply}");
            }
        }
        assert_eq!(asked.load(Ordering::SeqCst), 0, "a stranger reached them");

        let (status, reply) = browser.text(browser.request("POST", READ, &empty)).await?;
        assert_eq!(status, 200, "{reply}");
        assert!(reply.contains("\"last_day\":\"2026-12-21\""), "{reply}");
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        Ok::<_, anyhow::Error>(())
    }
    .await;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(10), serve).await???;
    journey
}
