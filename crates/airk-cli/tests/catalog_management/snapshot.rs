// SPDX-License-Identifier: Apache-2.0
//! Replay one authenticated HTTP sample when the native read measures changing
//! disk space, worker processes or job progress. Both clients use real framing.
use super::{Catalog, Editor, cli, common};
use airk_core::service::{ControlMethod, ControlRequest, ControlResponse, PROTOCOL_VERSION};
use airk_https::admin_plane::{AdminPlane, NativeDispatch};
use airk_ipc::endpoint::{Listener, endpoint, prepare_root, read_message, write_message};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{sync::Arc, time::Duration};

#[derive(Clone, Copy)]
pub(super) enum Read {
    Quota,
    Health,
    Workers,
    Progress,
}
impl Read {
    fn operation(self) -> &'static str {
        match self {
            Self::Quota => "usage.document",
            Self::Health => "service.health",
            Self::Workers => "service.workers",
            Self::Progress => "indexes.progress",
        }
    }
}

pub(super) fn retained(
    catalog: &mut Catalog<'_>,
    service: &common::Service,
    read: Read,
    input: Value,
) -> Result<()> {
    let op = read.operation();
    let (status, envelope) = catalog.browser(op, &input)?;
    ensure!(
        status == 200 && envelope["ok"] == true,
        "{op} HTTP sample unavailable: {status} {envelope}"
    );
    let ControlResponse::Health { observation } = service.request(ControlMethod::Health) else {
        anyhow::bail!("disposable service health unavailable");
    };
    let instance = observation.instance;
    let sample = Arc::new(envelope["result"].clone());
    let expected = Arc::new(input.clone());
    // Both Admin transports request vector counts inside the shared route.
    // The framed body and the separate CLI progress request keep their original shape.
    let mut expected_dispatch = input.clone();
    if matches!(read, Read::Progress) {
        expected_dispatch["progress"]["include_vector_counts"] = true.into();
    }
    let expected_dispatch = Arc::new(expected_dispatch);
    let fixture = tempfile::tempdir()?;
    let control = fixture.path().join("sample");
    prepare_root(&control)?;
    let origin = service.control.clone();
    let deadline = Duration::from_secs(20);
    common::block_on(async move {
        let mut listener = Listener::bind(&endpoint(&control, "control")?)?;
        let plane = AdminPlane::new(
            Arc::new(|_| Box::pin(async { anyhow::bail!("unexpected HTTP dispatch") })),
            instance,
        );
        let dispatch: NativeDispatch = Arc::new({
            let expected = expected_dispatch;
            let sample = sample.clone();
            move |method, check| {
                let response = (|| -> Result<ControlResponse> {
                    check().map_err(anyhow::Error::msg)?;
                    ensure!(
                        serde_json::to_value(method)? == *expected,
                        "editor {op} dispatched a different native request"
                    );
                    Ok(serde_json::from_value((*sample).clone())?)
                })();
                Box::pin(async move { response })
            }
        });
        let mut readers = tokio::task::spawn_blocking(move || -> Result<()> {
            let discovery: common::ctl::FixtureDiscovery =
                Arc::new(|| airkctl::install::Discovery::NotFound);
            let mut editor = Editor::open(&control, discovery.clone())?;
            let (status, editor_view) = editor.call(op, &input)?;
            ensure!(
                status == 200 && editor_view == envelope,
                "editor changed the frozen HTTP {op} envelope"
            );
            let (args, projection): (Vec<&str>, &Value) = match read {
                Read::Health => (vec!["service", "health"], &envelope["result"]),
                Read::Workers => (vec!["service", "rpc", "--stdin"], &envelope["result"]),
                Read::Progress => (
                    vec![
                        "--service-project",
                        input["progress"]["project"].as_str().context("project")?,
                        "progress",
                    ],
                    &envelope["result"],
                ),
                Read::Quota => (
                    vec![
                        "--service-project",
                        input["usage_document"]["project"]
                            .as_str()
                            .context("project")?,
                        "settings",
                        "project",
                        "quota_status",
                    ],
                    &envelope["result"]["document"],
                ),
            };
            let (code, rows) = cli(&control, discovery, &args, &input)?;
            ensure!(
                code == 0 && rows == [projection.clone()],
                "operator CLI changed the retained {op} response"
            );
            Ok(())
        });
        let (mut calls, mut reads) = (0, 0);
        let serve = async {
            loop {
                let mut connection = tokio::select! {
                    result = &mut readers => { result??; break; }
                    connection = listener.accept() => connection?,
                };
                let request: ControlRequest = read_message(&mut connection, deadline)
                    .await?
                    .context("missing fixture request")?;
                ensure!(
                    request.protocol == PROTOCOL_VERSION
                        && request.expected_instance.is_none_or(|id| id == instance)
                );
                let reply = match request.method {
                    method if serde_json::to_value(&method)? == *expected => {
                        reads += 1;
                        serde_json::from_value((*sample).clone())?
                    }
                    // Session setup still goes to the original isolated service with its actual
                    // instance fence. The snapshot listener has no catalog mutation handler.
                    method @ (ControlMethod::Health
                    | ControlMethod::WindowOpen { .. }
                    | ControlMethod::WindowRenew { .. }
                    | ControlMethod::WindowClose { .. }
                    | ControlMethod::ResolveProject { .. }) => {
                        airk_service::service_runtime::request_for_instance(
                            &origin, method, instance,
                        )
                        .await?
                    }
                    ControlMethod::AdminNativeOpen { deadline_ns } => {
                        plane.native_open(deadline_ns)
                    }
                    ControlMethod::AdminNativeCall {
                        session,
                        request_id,
                        operation,
                        body,
                        deadline_ns,
                    } => {
                        ensure!(
                            operation == op
                                && serde_json::from_str::<Value>(body.get())? == *expected
                        );
                        calls += 1;
                        plane
                            .native_call(
                                session,
                                request_id,
                                operation,
                                body,
                                deadline_ns,
                                dispatch.clone(),
                                Arc::new(|| true),
                            )
                            .await
                    }
                    ControlMethod::AdminNativeRead {
                        session,
                        request_id,
                        offset,
                    } => plane.native_read(session, request_id, offset),
                    ControlMethod::AdminNativeClose { session } => plane.native_close(session),
                    _ => ControlResponse::Failure {
                        code: "unexpected_snapshot_operation".into(),
                    },
                };
                write_message(&mut connection, &reply, deadline).await?;
            }
            ensure!(
                calls == 1 && reads >= 1,
                "missing framed or CLI {op} read: {calls} framed, {reads} native"
            );
            Ok(())
        };
        tokio::time::timeout(deadline, serve)
            .await
            .context("retained observation fixture deadline")?
    })
}
