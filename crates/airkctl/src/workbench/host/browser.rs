// SPDX-License-Identifier: Apache-2.0
//! A user-started helper owns the agent job and uses a retained native service connection.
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
use std::{io::Write, path::Path, time::Instant};
use tokio::{io::AsyncWrite, sync::mpsc, time::MissedTickBehavior};

pub(crate) fn open_browser(
    root: &Path,
    project: Option<QueryProjectId>,
    version: &str,
    name: impl Fn(QueryProjectId) -> String,
    notices: &mut dyn Write,
) -> Result<()> {
    #[cfg(target_os = "linux")]
    airk_process::unix_peer::require_socket_peer_proof()?;
    let descriptor =
        crate::admin::endpoint(root, version).map_err(|error| anyhow::anyhow!(error.code))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut host = Host::with_channel(OwnerChannel::BrowserHelper, &pending_packet_owner)
        .map_err(|code| anyhow::anyhow!(code))?;
    runtime.block_on(async {
        #[cfg(windows)]
        let health = airk_ipc::control::request_once(root, ControlMethod::Health, version, None)
            .await.context("workbench_helper_health_unavailable")?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let (health, health_peer) =
            airk_ipc::control::request_once_attested(root, ControlMethod::Health, version)
                .await.context("workbench_helper_health_unavailable")?;
        let ControlResponse::Health { observation } = health else {
            bail!("workbench_helper_health_unavailable");
        };
        let directory = std::env::current_dir().and_then(|dir| dir.canonicalize())
            .context("workbench_helper_folder_unavailable")?;
        let working_directory = directory.to_str().context("workbench_helper_folder_encoding")?;
        let address = endpoint::endpoint(root, "control").context("workbench_helper_connection")?;
        let mut stream = endpoint::connect(&address).await.context("workbench_helper_connection")?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let service_peer = {
            let peer = endpoint::server_peer(&stream).context("workbench_helper_peer_unverified")?;
            ensure!(
                health_peer.pid() == observation.process_id
                    && endpoint::same_live_peer(&health_peer, &peer)
                    && peer.image_is_current(),
                "workbench_helper_peer_unverified"
            );
            peer
        };
        endpoint::write_message(
            &mut stream,
            &ControlRequest {
                protocol: PROTOCOL_VERSION,
                expected_instance: Some(observation.instance),
                method: ControlMethod::WorkbenchRegisterHelper {
                    project,
                    working_directory: working_directory.into(),
                    owner_id: host.owner_id,
                },
            },
            HELPER_FRAME_DEADLINE,
        )
        .await.context("workbench_helper_connection")?;
        let (project, port) = match endpoint::read_message(&mut stream, HELPER_FRAME_DEADLINE)
            .await.context("workbench_helper_connection")?
        {
            Some(ControlResponse::WorkbenchHelperRegistered { project, port }) => (project, port),
            Some(ControlResponse::Failure { code }) => bail!("{code}"),
            _ => bail!("workbench_helper_unavailable"),
        };
        ensure!(
            port == descriptor.url.port() && observation.instance == descriptor.service_instance,
            "workbench_helper_listener_changed"
        );
        host.help_root = Some(root.to_path_buf());
        host.permission_instance = Some(observation.instance);
        host.recording =
            Recorder::start_browser(host.owner_id, root.to_path_buf(), observation.instance)
                .map(Some)
                .ok_or(RecordingRefusal::RecordingPeerUnverified);
        let path = format!("/admin/spaces/{project}/workbench/compose");
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let owner_live = || service_peer.image_is_current();
        #[cfg(windows)]
        let owner_live = || true;
        serve(stream, host, owner_live, || {
            let folder = terminal_line(working_directory);
            match crate::admin::open_path(root, &descriptor, &path) {
                Ok(()) => writeln!(
                    notices,
                    "Workbench is open in your browser for {}. Keep this terminal open while you use agent chat. Press Ctrl+C to stop. Agent working folder: {folder}.",
                    name(project)
                )?,
                Err(error) if error.code == "admin_open_failed" => writeln!(
                    notices,
                    "Could not open Workbench on this desktop. Use this URL in a browser signed in to AIRK:\nhttp://127.0.0.1:{port}{path}\nKeep this terminal open while you use agent chat. Press Ctrl+C to stop."
                )?,
                Err(error) => bail!(error.code),
            }
            notices.flush()?;
            Ok(())
        })
        .await
    })
}

fn terminal_line(value: &str) -> String {
    value.chars().filter(|ch| !ch.is_control()).collect()
}

async fn send(output: &mut (impl AsyncWrite + Unpin), frame: &serde_json::Value) -> Result<()> {
    endpoint::write_message_limited(output, frame, HELPER_FRAME_DEADLINE, HELPER_REPLY_BYTES).await
}

// Admission and queued Sends in tick can synchronously prepare evidence.
// Run each step on the blocking pool with exclusive custody of the host.
async fn drive<T: Send + 'static>(
    mut host: Host<'static>,
    step: impl FnOnce(&mut Host<'static>) -> T + Send + 'static,
) -> Result<(Host<'static>, T)> {
    tokio::task::spawn_blocking(move || {
        let result = step(&mut host);
        (host, result)
    })
    .await
    .context("Workbench browser helper host step failed")
}

pub(super) async fn serve(
    stream: Stream,
    mut host: Host<'static>,
    owner_live: impl Fn() -> bool,
    open_page: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let (mut input, mut output) = tokio::io::split(stream);
    let hello: RequestFrame =
        endpoint::read_message_limited(&mut input, HELPER_FRAME_DEADLINE, HELPER_REQUEST_BYTES)
            .await?
            .context("Workbench service hello absent")?;
    ensure!(owner_live(), "Workbench service exited");
    let id = hello.id;
    let (next, body) = drive(host, move |host| host.request(hello, Instant::now())).await?;
    host = next;
    let body = body.context("Workbench service hello absent")?;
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
        if !disconnected && !owner_live() {
            disconnected = true;
            (host, ()) = drive(host, |host| host.close(Instant::now(), true)).await?;
        }
        tokio::select! {
            _ = tick.tick() => {
                (host, ()) = drive(host, |host| host.tick(Instant::now())).await?;
            }
            next = requests.recv(), if !disconnected && !host.closed => {
                if let Some(frame) = next {
                    if !owner_live() {
                        disconnected = true;
                        (host, ()) = drive(host, |host| host.close(Instant::now(), true)).await?;
                        continue;
                    }
                    let id = frame.id;
                    let (next, value) = drive(host, move |host| host.request(frame, Instant::now())).await?;
                    host = next;
                    #[cfg(all(test, windows))]
                    if value.as_ref().is_some_and(|value| value["status"] == "workbench_admission_held") {
                        super::tests::pause_browser_claim_reply().await?;
                    }
                    if let Some(value) = value && send(&mut output, &reply(id, value)).await.is_err() {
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
            (host, ()) = drive(host, |host| host.close(Instant::now(), true)).await?;
        }
    }
    reader.abort();
    let _ = reader.await;
    Ok(())
}

#[cfg(test)]
mod tests;
