// SPDX-License-Identifier: Apache-2.0
//! Personal skills over a real loopback listener: a signed-in browser installs
//! them, and no other address or credential of the listener does.
use super::{browser_evidence::Browser, *};
use crate::admin_plane::AdminPlane;
use airk_ipc::{
    http_access,
    personal_skills::{PersonalSkills, Profile},
};
use serde_json::{Value, json};

const APPLY: &str = "/admin/api/v1/call/skills.apply";

#[tokio::test]
async fn only_the_signed_in_browser_installs_a_skill() -> anyhow::Result<()> {
    let held = BoundEndpoint::bind(None)?;
    let port = held.port()?;
    let f = fixture(port)?;
    let root = f._root.path();
    for folder in ["http-1", "home", "state"] {
        crate::local_ipc::prepare_root(&root.join(folder))?;
    }
    http_access::initialize(root, &f.endpoint)?;
    let token = http_access::load(root, &f.endpoint)?;
    let asked = Arc::new(AtomicUsize::new(0));
    let (counted, home, state) = (asked.clone(), root.join("home"), root.join("state"));
    let skill = home.join(".agents/skills/airk-review/SKILL.md");
    f.gateway.set_admin(Arc::new(
        AdminPlane::new(
            Arc::new(|_| Box::pin(async { anyhow::bail!("unexpected native dispatch") })),
            f.endpoint.service_instance,
        )
        .with_browser_access(root.to_owned(), f.endpoint.clone())
        .with_browser_skills(Arc::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(PersonalSkills::of_release(
                Profile::private(home.clone()),
                state.clone(),
            ))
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
        let mut change = json!({
            "client": "codex", "shared": false, "action": "install",
            "selection": {"kind": "names", "names": ["airk-review"]}
        });
        let preview = browser.request("POST", "/admin/api/v1/call/skills.preview", &change);
        let (status, review) = browser.text(preview).await?;
        assert_eq!(status, 200, "{review}");
        let review: Value = serde_json::from_str(&review)?;
        change["request_id"] = review["result"]["request_id"].clone();
        change["confirm"] = Value::Null;
        assert_eq!(asked.load(Ordering::SeqCst), 1);

        // An approved request is worth nothing without the session.
        let bearer = |mut request: Request<Full<Bytes>>| -> anyhow::Result<_> {
            let secret = format!("Bearer {token}").parse()?;
            request
                .headers_mut()
                .insert(http::header::AUTHORIZATION, secret);
            Ok(request)
        };
        let program = |path: &str, body: &Value| -> anyhow::Result<_> {
            let mut request = bearer(stranger.request("POST", path, body))?;
            for name in ["origin", "sec-fetch-site", "x-airk-request"] {
                request.headers_mut().remove(name);
            }
            let accepted = "application/json, text/event-stream".parse()?;
            request.headers_mut().insert(http::header::ACCEPT, accepted);
            Ok(request)
        };
        let own = |request| stranger.text(request);
        assert_eq!(own(stranger.request("POST", APPLY, &change)).await?.0, 401);
        assert_eq!(
            own(bearer(stranger.request("POST", APPLY, &change))?)
                .await?
                .0,
            401
        );
        let mut foreign = browser.request("POST", APPLY, &change);
        foreign
            .headers_mut()
            .insert("origin", "http://elsewhere.invalid".parse()?);
        assert_eq!(browser.text(foreign).await?.0, 403);

        // None of the four names reaches personal folders through another route.
        let list = json!({"client": "codex", "shared": false});
        let compare = json!({"client": "codex", "shared": false, "name": "airk-review"});
        let mut preview = change.clone();
        preview.as_object_mut().unwrap().remove("request_id");
        preview.as_object_mut().unwrap().remove("confirm");
        for (operation, body) in [
            ("skills.list", &list),
            ("skills.preview", &preview),
            ("skills.apply", &change),
            ("skills.compare", &compare),
        ] {
            let call = json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": operation, "arguments": body}
            });
            let direct = format!("/api/v1/{operation}");
            let tool = format!("/api/v1/tools/{operation}");
            let scoped = format!(
                "/admin/api/v1/spaces/prj_01010101010101010101010101010101/call/{operation}"
            );
            let unadmitted = format!("/admin/api/v1/call/{operation}");
            let (status, _) = stranger
                .text(bearer(stranger.request("POST", &unadmitted, body))?)
                .await?;
            assert_eq!(status, 401, "{operation}");
            for (path, body) in [
                ("/mcp", &call),
                (direct.as_str(), body),
                (tool.as_str(), body),
                (scoped.as_str(), body),
            ] {
                let (status, reply) = stranger.text(program(path, body)?).await?;
                assert!(!reply.contains("\"results\""), "{path} {status}: {reply}");
                let (status, reply) = browser.text(browser.request("POST", path, body)).await?;
                assert!(!reply.contains("\"results\""), "{path} {status}: {reply}");
            }
            assert_eq!(
                asked.load(Ordering::SeqCst),
                1,
                "another route reached {operation}"
            );
        }
        assert_eq!(
            asked.load(Ordering::SeqCst),
            1,
            "another route reached the skills"
        );
        assert!(!skill.exists());

        let (status, reply) = browser
            .text(browser.request("POST", APPLY, &change))
            .await?;
        assert_eq!(status, 200, "{reply}");
        assert!(reply.contains("\"complete\":true"), "{reply}");
        assert!(skill.is_file());
        Ok::<_, anyhow::Error>(())
    }
    .await;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(10), serve).await???;
    journey
}
