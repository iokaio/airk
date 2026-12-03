// SPDX-License-Identifier: Apache-2.0
//! A user-started helper keeps the agent job and uses a retained service pipe.
use super::{
    Host, OwnerChannel, Recorder, RecordingRefusal, RequestFrame, TICK, pending_packet_owner, reply,
};
use airk_core::{
    index_catalog::QueryProjectId,
    service::{ControlMethod, ControlRequest, ControlResponse, PROTOCOL_VERSION},
};
use airk_ipc::{
    endpoint::{self, Stream},
    workbench::{
        HELPER_FRAME_DEADLINE, HELPER_REPLY_BYTES, HELPER_REQUEST_BYTES, read_helper_frame,
    },
};
use anyhow::{Context, Result, bail, ensure};
use std::{path::Path, time::Instant};
use tokio::{io::AsyncWrite, sync::mpsc, time::MissedTickBehavior};

pub(crate) fn open_browser(
    root: &Path,
    project: Option<QueryProjectId>,
    version: &str,
) -> Result<()> {
    let descriptor =
        crate::admin::endpoint(root, version).map_err(|error| anyhow::anyhow!(error.code))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut host = Host::with_channel(OwnerChannel::BrowserHelper, &pending_packet_owner)
        .map_err(|code| anyhow::anyhow!(code))?;
    runtime.block_on(async {
        let health =
            airk_ipc::control::request_once(root, ControlMethod::Health, version, None).await?;
        let ControlResponse::Health { observation } = health else {
            bail!("Workbench service identity unavailable");
        };
        let directory = std::env::current_dir()?.canonicalize()?;
        let working_directory = directory
            .to_str()
            .context("Workbench folder must be UTF-8")?
            .into();
        let address = endpoint::endpoint(root, "control")?;
        let mut stream = endpoint::connect(&address).await?;
        endpoint::write_message(
            &mut stream,
            &ControlRequest {
                protocol: PROTOCOL_VERSION,
                expected_instance: Some(observation.instance),
                method: ControlMethod::WorkbenchRegisterHelper {
                    project,
                    working_directory,
                    owner_id: host.owner_id,
                },
            },
            HELPER_FRAME_DEADLINE,
        )
        .await?;
        let Some(ControlResponse::WorkbenchHelperRegistered { project, port }) =
            endpoint::read_message(&mut stream, HELPER_FRAME_DEADLINE).await?
        else {
            bail!("Workbench helper registration refused");
        };
        ensure!(
            port == descriptor.url.port() && observation.instance == descriptor.service_instance,
            "Workbench listener identity changed"
        );
        host.help_root = Some(root.to_path_buf());
        host.recording =
            Recorder::start_browser(host.owner_id, root.to_path_buf(), observation.instance)
                .map(Some)
                .ok_or(RecordingRefusal::RecordingPeerUnverified);
        let path = format!("/admin/spaces/{project}/workbench/compose");
        serve(stream, &mut host, || {
            crate::admin::open_path(root, &descriptor, &path)
                .map_err(|error| anyhow::anyhow!(error.code))
        })
        .await
    })
}

async fn send(output: &mut (impl AsyncWrite + Unpin), frame: &serde_json::Value) -> Result<()> {
    endpoint::write_message_limited(output, frame, HELPER_FRAME_DEADLINE, HELPER_REPLY_BYTES).await
}

pub(super) async fn serve(
    stream: Stream,
    host: &mut Host<'_>,
    open_page: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let (mut input, mut output) = tokio::io::split(stream);
    let hello: RequestFrame =
        endpoint::read_message_limited(&mut input, HELPER_FRAME_DEADLINE, HELPER_REQUEST_BYTES)
            .await?
            .context("Workbench service hello absent")?;
    let id = hello.id;
    let body = host
        .request(hello, Instant::now())
        .context("Workbench service hello absent")?;
    ensure!(body["status"] == "hello", "Workbench service hello refused");
    send(&mut output, &reply(id, body)).await?;
    open_page()?;

    let (frames, mut requests) = mpsc::channel::<RequestFrame>(1);
    let reader = tokio::spawn(async move {
        while let Ok(Some(frame)) = read_helper_frame(&mut input, HELPER_REQUEST_BYTES).await {
            if frames.send(frame).await.is_err() {
                break;
            }
        }
    });
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut disconnected = false;
    while !host.closed || !host.settled() {
        tokio::select! {
            _ = tick.tick() => host.tick(Instant::now()),
            next = requests.recv(), if !disconnected && !host.closed => {
                if let Some(frame) = next {
                    let id = frame.id;
                    if let Some(value) = host.request(frame, Instant::now())
                        && send(&mut output, &reply(id, value)).await.is_err()
                    {
                        disconnected = true;
                    }
                } else {
                    disconnected = true;
                }
            }
        }
        for event in std::mem::take(&mut host.outcomes) {
            if !disconnected && send(&mut output, &event).await.is_err() {
                disconnected = true;
            }
        }
        if disconnected && !host.closed {
            host.close(Instant::now(), true);
        }
    }
    reader.abort();
    let _ = reader.await;
    Ok(())
}
