// SPDX-License-Identifier: Apache-2.0
//! Replay and recovery over the real authenticated loopback event route.
use super::*;
use crate::admin_plane::{AdminPlane, WorkbenchEventSource, WorkbenchRead};
use airk_core::service_events::{
    workbench::{
        WorkbenchEventPage, WorkbenchEventPosition, WorkbenchEventScope, WorkbenchNativeEvent,
    },
    workbench_lifecycle::{WorkbenchOwnerEvent, WorkbenchTurnCursor},
};
use airk_endpoint::admin_contract::workbench_events::WorkbenchStreamResync;
use airk_ipc::http_access::{self, LaunchReply};
use http_body_util::BodyExt;
use hyper::{Response, client::conn::http1};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::{future::Future, pin::Pin};
use tokio::sync::Notify;

const PROJECT: &str = "prj_11111111111111111111111111111111";
const OTHER_PROJECT: &str = "prj_22222222222222222222222222222222";
const OWNER: Incarnation = Incarnation::from_bytes([7; 16]);
const CONVERSATION: Incarnation = Incarnation::from_bytes([8; 16]);
const FIRST: Incarnation = Incarnation::from_bytes([9; 16]);
const SLOW: Incarnation = Incarnation::from_bytes([10; 16]);

#[derive(Default)]
struct Observed {
    requests: Mutex<Vec<(WorkbenchEventScope, u64)>>,
    slow_page: Notify,
}

struct EventSource(Arc<Observed>);

impl WorkbenchEventSource for EventSource {
    fn owner_id(&self) -> Incarnation {
        OWNER
    }

    fn is_live(&self) -> bool {
        true
    }

    fn read(
        &self,
        query: WorkbenchRead,
    ) -> Pin<Box<dyn Future<Output = Result<WorkbenchEventPage, WorkbenchStreamResync>> + Send>>
    {
        let observed = self.0.clone();
        Box::pin(async move {
            let WorkbenchEventScope::Turn {
                conversation_id,
                click_id,
            } = query.scope
            else {
                panic!("unexpected fixture stream scope");
            };
            assert_eq!(conversation_id, CONVERSATION);
            assert!(click_id == FIRST || click_id == SLOW);
            assert!(
                !query.current,
                "reconnecting must not change the observation mode"
            );
            let after = query.position.as_ref().map_or(0, |position| position.after);
            observed
                .requests
                .lock()
                .unwrap()
                .push((query.scope.clone(), after));
            let tail = if click_id == SLOW { 12 } else { 2 };
            let through = query
                .position
                .and_then(|position| position.through)
                .unwrap_or(tail);
            let events = (after + 1..=through)
                .map(|sequence| WorkbenchNativeEvent::Owner {
                    event: Box::new(WorkbenchOwnerEvent::Output {
                        cursor: WorkbenchTurnCursor {
                            owner_id: OWNER,
                            conversation_id,
                            click_id,
                            sequence: u32::try_from(sequence).unwrap(),
                        },
                        text: if click_id == SLOW {
                            "x".repeat(400 * 1024)
                        } else {
                            format!("native output {sequence}")
                        },
                    }),
                })
                .collect();
            if click_id == SLOW {
                observed.slow_page.notify_one();
            }
            Ok(WorkbenchEventPage {
                events,
                snapshot: None,
                next: None,
                tail: WorkbenchEventPosition {
                    source_generation: OWNER,
                    scope: query.scope,
                    after: tail,
                    through: None,
                },
                gap: false,
            })
        })
    }
}

fn boundary_plane(
    state: &std::path::Path,
    endpoint: &EndpointDescriptor,
    observed: Arc<Observed>,
) -> Arc<AdminPlane> {
    Arc::new(
        AdminPlane::new(
            Arc::new(|_| {
                Box::pin(async { anyhow::bail!("event recovery tried a native mutation") })
            }),
            endpoint.service_instance,
        )
        .with_browser_access(state.to_path_buf(), endpoint.clone())
        .with_browser_event_source(Arc::new(move |_| {
            Some(Arc::new(EventSource(observed.clone())))
        })),
    )
}

struct Wire {
    _sender: http1::SendRequest<Full<Bytes>>,
    driver: tokio::task::JoinHandle<Result<(), hyper::Error>>,
}

impl Wire {
    async fn send(
        port: u16,
        req: Request<Full<Bytes>>,
    ) -> anyhow::Result<(Self, Response<Incoming>)> {
        let socket = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        let (mut sender, conn) = http1::handshake(TokioIo::new(socket)).await?;
        let driver = tokio::spawn(conn);
        let response = sender.send_request(req).await?;
        Ok((
            Self {
                _sender: sender,
                driver,
            },
            response,
        ))
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        self.driver.abort();
    }
}

async fn cookie(port: u16, token: &str) -> anyhow::Result<http::HeaderValue> {
    let host = format!("127.0.0.1:{port}");
    let bookmark = format!("/admin/spaces/{PROJECT}/workbench/compose");
    let launch = Request::post(http_access::LAUNCH_PATH)
        .header("host", &host)
        .header("origin", format!("http://{host}"))
        .header("x-airk-request", "1")
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {token}"))
        .body(Full::new(Bytes::from(
            json!({"target":bookmark}).to_string(),
        )))?;
    let (_wire, launched) = Wire::send(port, launch).await?;
    assert_eq!(launched.status(), 200);
    let LaunchReply { proof } =
        serde_json::from_slice(&launched.into_body().collect().await?.to_bytes())?;
    let enter = Request::get(format!("{}?l={proof}", http_access::ENTER_PATH))
        .header("host", &host)
        .header("sec-fetch-site", "none")
        .body(Full::new(Bytes::new()))?;
    let (_wire, entered) = Wire::send(port, enter).await?;
    assert_eq!(entered.status(), 303);
    assert_eq!(entered.headers()[http::header::LOCATION], bookmark);
    let (cookie, _) = entered.headers()[http::header::SET_COOKIE]
        .to_str()?
        .split_once(';')
        .context("browser cookie missing")?;
    Ok(http::HeaderValue::from_str(cookie)?)
}

struct EventStream {
    _wire: Wire,
    body: Incoming,
    pending: Vec<u8>,
}

impl EventStream {
    async fn open(
        port: u16,
        cookie: &http::HeaderValue,
        project: &str,
        click: Incarnation,
        cursor: Option<Value>,
    ) -> anyhow::Result<Self> {
        let host = format!("127.0.0.1:{port}");
        let mut input = json!({"workbench":{"scope":{"kind":"turn","conversation_id":CONVERSATION,"click_id":click}}});
        if let Some(cursor) = cursor {
            input["workbench"]["cursor"] = cursor;
        }
        let request = Request::post(format!("/admin/api/v1/spaces/{project}/events"))
            .header("host", &host)
            .header("origin", format!("http://{host}"))
            .header("sec-fetch-site", "same-origin")
            .header("x-airk-request", "1")
            .header("content-type", "application/json")
            .header("cookie", cookie)
            .body(Full::new(Bytes::from(input.to_string())))?;
        let (wire, response) = Wire::send(port, request).await?;
        if response.status() != 200 {
            let status = response.status();
            let body = response.into_body().collect().await?.to_bytes();
            anyhow::bail!(
                "event subscription for {project}/{click} returned {status}: {}",
                String::from_utf8_lossy(&body)
            );
        }
        assert!(
            response.headers()[http::header::CONTENT_TYPE]
                .to_str()?
                .starts_with("application/x-ndjson")
        );
        Ok(Self {
            _wire: wire,
            body: response.into_body(),
            pending: Vec::new(),
        })
    }

    async fn next(&mut self) -> anyhow::Result<Option<Value>> {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Some(end) = self.pending.iter().position(|byte| *byte == b'\n') {
                    let row = serde_json::from_slice(&self.pending[..end])?;
                    self.pending.drain(..=end);
                    return Ok(Some(row));
                }
                let Some(frame) = self.body.frame().await.transpose()? else {
                    anyhow::ensure!(self.pending.is_empty(), "partial NDJSON line");
                    return Ok(None);
                };
                if let Ok(data) = frame.into_data() {
                    self.pending.extend_from_slice(&data);
                }
            }
        })
        .await?
    }

    async fn end(&mut self, reason: &str) -> anyhow::Result<()> {
        assert_eq!(
            self.next().await?,
            Some(json!({"kind":"resync","reason":reason}))
        );
        assert_eq!(self.next().await?, Some(json!({"kind":"closing"})));
        assert!(self.next().await?.is_none());
        Ok(())
    }
}

fn output(click: Incarnation, sequence: u32, text: String) -> Value {
    json!({"kind":"owner","event":{"kind":"output","cursor": {
        "owner_id":OWNER,"conversation_id":CONVERSATION,"click_id":click,"sequence":sequence
    },"text":text}})
}

#[tokio::test]
async fn browser_boundary_recovers_complete_events_over_authenticated_loopback()
-> anyhow::Result<()> {
    let held = BoundEndpoint::bind(None)?;
    let port = held.port()?;
    let f = fixture(port)?;
    crate::local_ipc::prepare_root(&f._root.path().join("http-1"))?;
    http_access::initialize(f._root.path(), &f.endpoint)?;
    let key = http_access::load(f._root.path(), &f.endpoint)?;
    let observed = Arc::new(Observed::default());
    let first_plane = boundary_plane(f._root.path(), &f.endpoint, observed.clone());
    f.gateway.set_admin(first_plane.clone());
    let shutdown = CancellationToken::new();
    let task = {
        let gateway = f.gateway.clone();
        let stop = shutdown.clone();
        tokio::spawn(async move { gateway.run(held, stop).await })
    };
    let check = async {
        let cookie = cookie(port, &key).await?;
        let mut first = EventStream::open(port, &cookie, PROJECT, FIRST, None).await?;
        let frame = first.next().await?.context("first event absent")?;
        assert_eq!(frame["event"], output(FIRST, 1, "native output 1".into()));
        let cursor = frame["cursor"].clone();
        assert!(cursor.is_string());
        drop(first);

        let mut crossed =
            EventStream::open(port, &cookie, OTHER_PROJECT, FIRST, Some(cursor.clone())).await?;
        crossed.end("cursor_unavailable").await?;
        let mut resumed =
            EventStream::open(port, &cookie, PROJECT, FIRST, Some(cursor.clone())).await?;
        let event = resumed.next().await?.context("replayed event absent")?;
        assert_eq!(event["event"], output(FIRST, 2, "native output 2".into()));
        assert!(
            observed
                .requests
                .lock()
                .unwrap()
                .iter()
                .any(|(scope, after)| {
                    scope
                        == &(WorkbenchEventScope::Turn {
                            conversation_id: CONVERSATION,
                            click_id: FIRST,
                        })
                        && *after == 1
                })
        );

        let mut slow = EventStream::open(port, &cookie, PROJECT, SLOW, None).await?;
        tokio::time::timeout(Duration::from_secs(5), observed.slow_page.notified()).await?;
        let mut sequence = 1;
        loop {
            let line = slow
                .next()
                .await?
                .context("overflow ended without resync")?;
            if line["kind"] == "resync" {
                assert_eq!(line, json!({"kind":"resync","reason":"overflow"}));
                break;
            }
            assert_eq!(
                line["event"],
                output(SLOW, sequence, "x".repeat(400 * 1024))
            );
            sequence += 1;
        }
        assert!(
            (2..=12).contains(&sequence),
            "expected a complete prefix before overflow"
        );
        assert_eq!(slow.next().await?, Some(json!({"kind":"closing"})));
        assert!(slow.next().await?.is_none());

        first_plane.end();
        resumed.end("service_restarted").await?;
        let held_next = BoundEndpoint::bind(None)?;
        let next_port = held_next.port()?;
        let next = fixture_with_instance(next_port, Incarnation::from_bytes([33; 16]))?;
        let replacement = Arc::new(Observed::default());
        http_access::initialize(f._root.path(), &next.endpoint)?;
        anyhow::ensure!(
            http_access::load(f._root.path(), &next.endpoint)? == key,
            "an ordinary replacement changed the persistent credential"
        );
        next.gateway.set_admin(boundary_plane(
            f._root.path(),
            &next.endpoint,
            replacement.clone(),
        ));
        let stop_next = CancellationToken::new();
        let task_next = {
            let gateway = next.gateway.clone();
            let stop = stop_next.clone();
            tokio::spawn(async move { gateway.run(held_next, stop).await })
        };
        let replacement_check = async {
            let mut stale =
                EventStream::open(next_port, &cookie, PROJECT, FIRST, Some(cursor)).await?;
            stale.end("cursor_unavailable").await?;
            assert!(
                replacement.requests.lock().unwrap().is_empty(),
                "old cursor reached the replacement provider"
            );
            let mut reopened = EventStream::open(next_port, &cookie, PROJECT, FIRST, None).await?;
            assert_eq!(
                reopened.next().await?.context("replacement event absent")?["event"],
                output(FIRST, 1, "native output 1".into())
            );
            Ok::<_, anyhow::Error>(())
        }
        .await;
        stop_next.cancel();
        tokio::time::timeout(Duration::from_secs(5), task_next).await???;
        replacement_check
    }
    .await;
    shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(5), task).await???;
    check
}
