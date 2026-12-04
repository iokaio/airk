// SPDX-License-Identifier: Apache-2.0
//! A user-started helper owns the agent job and uses a retained native service connection.
use super::{
    Host, OwnerChannel, Recorder, RecordingRefusal, Request, RequestFrame, TICK,
    pending_packet_owner, refusal, reply,
};
use airk_core::{
    index_catalog::QueryProjectId,
    service::{ControlMethod, ControlRequest, ControlResponse, PROTOCOL_VERSION},
    workbench_owner::WorkbenchOwnerOutcome,
    workbench_scoring::{Request as ScoringRequest, ScoringUse, Status},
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
        let health =
            airk_ipc::control::request_once(root, ControlMethod::Health, version, None).await?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let (health, health_peer) =
            airk_ipc::control::request_once_attested(root, ControlMethod::Health, version).await?;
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
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let service_peer = {
            let peer = endpoint::server_peer(&stream)?;
            ensure!(
                health_peer.pid() == observation.process_id
                    && endpoint::same_live_peer(&health_peer, &peer)
                    && peer.image_is_current(),
                "Workbench service peer differs"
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
        let scoring = ScoringOwner {
            root,
            version,
            instance: observation.instance,
            reviewed: None,
        };
        serve(stream, &mut host, owner_live, Some(scoring), || {
            crate::admin::open_path(root, &descriptor, &path)
                .map_err(|error| anyhow::anyhow!(error.code))
        })
        .await
    })
}

/// Lives only behind the user-started helper's retained service pipe.
pub(super) struct ScoringOwner<'a> {
    root: &'a Path,
    version: &'a str,
    instance: airk_core::identity::Incarnation,
    reviewed: Option<Status>,
}

impl ScoringOwner<'_> {
    async fn control(&self, request: ScoringRequest) -> Result<Status, super::Refusal> {
        match airk_ipc::control::request_once(
            self.root,
            ControlMethod::WorkbenchScoring { request },
            self.version,
            Some(self.instance),
        )
        .await
        {
            Ok(ControlResponse::WorkbenchScoring { scoring }) => Ok(scoring),
            _ => Err("scoring_offer_unavailable"),
        }
    }

    async fn request(
        &mut self,
        request: Request,
        owner_live: &impl Fn() -> bool,
    ) -> Result<serde_json::Value, super::Refusal> {
        match request {
            Request::ScoringReview {} => {
                self.reviewed = None;
                let status = self.control(ScoringRequest::Status).await?;
                if !owner_live() {
                    return Err("scoring_owner_unverified");
                }
                let download = status.download.clone().ok_or("scoring_offer_unavailable")?;
                confirmed_request(&status, &status, &download.profile_id)?;
                self.reviewed = Some(status);
                super::outcome(WorkbenchOwnerOutcome::ScoringReviewed { download })
            }
            Request::ScoringDownload(input) => {
                if !input.confirmed {
                    return Err("scoring_download_refused");
                }
                let reviewed = self.reviewed.take().ok_or("scoring_offer_stale")?;
                let current = self.control(ScoringRequest::Status).await?;
                let enable = confirmed_request(&reviewed, &current, &input.profile_id)?;
                if !owner_live() {
                    return Err("scoring_owner_unverified");
                }
                self.control(enable).await?;
                super::outcome(WorkbenchOwnerOutcome::ScoringStarted {})
            }
            _ => Err("scoring_owner_unverified"),
        }
    }
}

fn confirmed_request(
    reviewed: &Status,
    current: &Status,
    profile_id: &str,
) -> Result<ScoringRequest, super::Refusal> {
    let download = current
        .download
        .as_ref()
        .ok_or("scoring_offer_unavailable")?;
    if download.profile_id != profile_id
        || download.bytes == 0
        || current.search_enabled
        || current.configuration_revision != reviewed.configuration_revision
        || current.offer != reviewed.offer
        || current.download != reviewed.download
    {
        return Err("scoring_offer_stale");
    }
    Ok(ScoringRequest::Enable {
        expected_revision: current.configuration_revision.clone(),
        profile_sha256: current.offer.ok_or("scoring_offer_unavailable")?,
        purpose: ScoringUse::Search,
    })
}

async fn send(output: &mut (impl AsyncWrite + Unpin), frame: &serde_json::Value) -> Result<()> {
    endpoint::write_message_limited(output, frame, HELPER_FRAME_DEADLINE, HELPER_REPLY_BYTES).await
}

pub(super) async fn serve(
    stream: Stream,
    host: &mut Host<'_>,
    owner_live: impl Fn() -> bool,
    mut scoring: Option<ScoringOwner<'_>>,
    open_page: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let (mut input, mut output) = tokio::io::split(stream);
    let hello: RequestFrame =
        endpoint::read_message_limited(&mut input, HELPER_FRAME_DEADLINE, HELPER_REQUEST_BYTES)
            .await?
            .context("Workbench service hello absent")?;
    ensure!(owner_live(), "Workbench service exited");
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
        if !disconnected && !owner_live() {
            disconnected = true;
            host.close(Instant::now(), true);
        }
        tokio::select! {
            _ = tick.tick() => host.tick(Instant::now()),
            next = requests.recv(), if !disconnected && !host.closed => {
                if let Some(frame) = next {
                    if !owner_live() {
                        disconnected = true;
                        host.close(Instant::now(), true);
                        continue;
                    }
                    let id = frame.id;
                    let request = serde_json::from_str::<Request>(frame.request.get());
                    let value = match (scoring.as_mut(), request) {
                        (Some(owner), Ok(request @ (Request::ScoringReview {} | Request::ScoringDownload(_))))
                            if host.is_browser_feedback_owner() => {
                            Some(owner.request(request, &owner_live).await.unwrap_or_else(refusal))
                        }
                        _ => host.request(frame, Instant::now()),
                    };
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
            host.close(Instant::now(), true);
        }
    }
    reader.abort();
    let _ = reader.await;
    Ok(())
}

#[cfg(test)]
mod scoring_tests {
    use super::*;
    use airk_core::{
        identity::Sha256Digest,
        workbench_scoring::{Backend, DownloadOffer, Target},
    };

    #[test]
    fn browser_confirmation_requires_the_current_profile_exact_bytes_and_revision() {
        let reviewed = Status {
            schema: "airk.workbench.scoring-status/1".into(),
            configuration_revision: "seen".into(),
            search_enabled: false,
            screen_context_enabled: false,
            target: Some(Target::WindowsX64),
            routes: vec![],
            offer: Some(Sha256Digest::from_bytes([42; 32])),
            ordinary_retrieval: true,
            download: Some(DownloadOffer {
                profile_id: "catalog-profile".into(),
                model: "Qwen3-Reranker-0.6B".into(),
                bytes: 100,
                adapter: "fixture".into(),
                backend: Backend::Cpu,
            }),
            acquisition: None,
        };
        assert!(matches!(
            confirmed_request(&reviewed, &reviewed, "catalog-profile"),
            Ok(ScoringRequest::Enable { expected_revision, profile_sha256, purpose: ScoringUse::Search })
                if expected_revision == "seen" && Some(profile_sha256) == reviewed.offer
        ));
        assert!(confirmed_request(&reviewed, &reviewed, "other-profile").is_err());
        let mut changed = reviewed.clone();
        changed.download.as_mut().unwrap().bytes += 1;
        assert!(confirmed_request(&reviewed, &changed, "catalog-profile").is_err());
        changed = reviewed.clone();
        changed.configuration_revision.push_str("-new");
        assert!(confirmed_request(&reviewed, &changed, "catalog-profile").is_err());
        changed = reviewed.clone();
        changed.offer = Some(Sha256Digest::from_bytes([43; 32]));
        assert!(confirmed_request(&reviewed, &changed, "catalog-profile").is_err());
    }
}
