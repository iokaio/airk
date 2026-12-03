// SPDX-License-Identifier: Apache-2.0
//! One owner-authenticated scoring acquisition job at a time.

mod cache;

use airk_core::{
    agent_assist::settings::store,
    identity::Sha256Digest,
    workbench_scoring::{
        AcquisitionFailure, AcquisitionPhase, AcquisitionSource, AcquisitionStatus, Profile,
        Request,
    },
};
use airk_process::directory::OpenedDirectory;
use cache::{Cache, copy_pinned, staged_name};
use std::{
    ffi::OsStr,
    fs::File,
    io::{Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::super::arbiter::download::{self, Failure, PartBudget};

#[derive(Default)]
pub(in crate::service_runtime) struct Owner {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    active: Option<Active>,
    latest: Option<(Sha256Digest, AcquisitionStatus)>,
    closing: bool,
}

struct Active {
    digest: Sha256Digest,
    cancel: CancellationToken,
    job: JoinHandle<()>,
}

fn status(
    phase: AcquisitionPhase,
    source: Option<AcquisitionSource>,
    failure: Option<AcquisitionFailure>,
) -> AcquisitionStatus {
    AcquisitionStatus {
        phase,
        source,
        failure,
    }
}

impl Owner {
    pub(super) fn busy(&self) -> bool {
        self.state.lock().is_ok_and(|state| {
            state
                .active
                .as_ref()
                .is_some_and(|active| !active.job.is_finished())
        })
    }

    pub(super) fn observation(
        &self,
        control: &Path,
        profile: &Profile,
    ) -> Option<AcquisitionStatus> {
        let digest = profile.digest().ok()?;
        {
            let state = self.state.lock().ok()?;
            if let Some((last, observed)) = state.latest
                && last == digest
            {
                let stopped_without_result = observed.phase == AcquisitionPhase::Running
                    && state
                        .active
                        .as_ref()
                        .is_some_and(|active| active.job.is_finished());
                return Some(if stopped_without_result {
                    status(
                        AcquisitionPhase::Failed,
                        observed.source,
                        Some(AcquisitionFailure::CacheRefused),
                    )
                } else {
                    observed
                });
            }
        }
        match Cache::open(control, profile, false).and_then(|cache| {
            cache
                .map(|cache| cache.source())
                .transpose()
                .map(Option::flatten)
        }) {
            Ok(Some(source)) => Some(status(AcquisitionPhase::Ready, Some(source), None)),
            Ok(None) => Some(status(AcquisitionPhase::Absent, None, None)),
            Err(_) => Some(status(
                AcquisitionPhase::Failed,
                None,
                Some(AcquisitionFailure::CacheRefused),
            )),
        }
    }

    pub(super) fn request(
        self: &Arc<Self>,
        control: PathBuf,
        profile: Profile,
        request: Request,
    ) -> Result<(), &'static str> {
        let (expected, digest) = request.owner_binding().ok_or("scoring_operation_invalid")?;
        if profile.digest().ok() != Some(digest) {
            return Err("scoring_offer_unavailable");
        }
        let expected = expected.to_owned();
        let mut state = self
            .state
            .lock()
            .map_err(|_| "scoring_acquisition_unavailable")?;
        if state.closing {
            return Err("scoring_acquisition_unavailable");
        }
        if state
            .active
            .as_ref()
            .is_some_and(|active| active.job.is_finished())
        {
            state.active.take();
        }
        if matches!(request, Request::Cancel { .. }) {
            let active = state
                .active
                .as_ref()
                .filter(|active| active.digest == digest)
                .ok_or("scoring_acquisition_not_running")?;
            active.cancel.cancel();
            return Ok(());
        }
        if state.active.is_some() {
            return Err("scoring_acquisition_busy");
        }
        let cancel = CancellationToken::new();
        let worker_cancel = cancel.clone();
        let owner = self.clone();
        let runtime = tokio::runtime::Handle::current();
        state.latest = Some((digest, status(AcquisitionPhase::Running, None, None)));
        let job = tokio::task::spawn_blocking(move || {
            let result = runtime.block_on(work(
                &control,
                &profile,
                request,
                &expected,
                &worker_cancel,
                |source| {
                    if let Ok(mut state) = owner.state.lock() {
                        state.latest = Some((
                            digest,
                            status(AcquisitionPhase::Running, Some(source), None),
                        ));
                    }
                },
            ));
            if let Ok(mut state) = owner.state.lock() {
                let previous = state.latest.and_then(|(_, entry)| entry.source);
                state.latest = Some((
                    digest,
                    match result {
                        Ok(Some(source)) => status(AcquisitionPhase::Ready, Some(source), None),
                        Ok(None) => status(AcquisitionPhase::Absent, None, None),
                        Err(failure) => status(AcquisitionPhase::Failed, previous, Some(failure)),
                    },
                ));
            }
        });
        state.active = Some(Active {
            digest,
            cancel,
            job,
        });
        Ok(())
    }

    pub(in crate::service_runtime) async fn close(&self) {
        let active = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.closing = true;
            state.active.take()
        };
        if let Some(active) = active {
            active.cancel.cancel();
            let _ = active.job.await;
        }
    }
}

fn check(expected: &str, cancel: &CancellationToken) -> Result<(), AcquisitionFailure> {
    if cancel.is_cancelled() {
        return Err(AcquisitionFailure::Canceled);
    }
    if store().is_none_or(|store| store.document("").revision != expected) {
        return Err(AcquisitionFailure::StaleSettings);
    }
    Ok(())
}

fn cache_error(error: anyhow::Error) -> AcquisitionFailure {
    if airk_store::capacity::is_storage_pressure(&error) {
        AcquisitionFailure::StoragePressure
    } else {
        AcquisitionFailure::CacheRefused
    }
}

fn download_error(error: Failure) -> AcquisitionFailure {
    match error {
        Failure::Canceled => AcquisitionFailure::Canceled,
        Failure::Integrity(_) => AcquisitionFailure::Integrity,
        Failure::Local(error) => cache_error(error),
        Failure::Source(_) | Failure::Deadline => AcquisitionFailure::SourceUnavailable,
    }
}

async fn retrieve(
    item: &airk_core::workbench_scoring::ScoringAsset,
    writer: &mut File,
    cancel: &CancellationToken,
    report: &impl Fn(AcquisitionSource),
) -> Result<AcquisitionSource, AcquisitionFailure> {
    let mut used_fallback = false;
    for part in &item.parts {
        let offset = writer
            .stream_position()
            .map_err(|error| cache_error(error.into()))?;
        let mut budget = PartBudget::for_part(part.bytes);
        match download::part(part, 0, &mut budget, writer, cancel).await {
            Ok(()) => {}
            Err(Failure::Source(_)) => {
                writer
                    .set_len(offset)
                    .map_err(|error| cache_error(error.into()))?;
                writer
                    .seek(SeekFrom::Start(offset))
                    .map_err(|error| cache_error(error.into()))?;
                used_fallback = true;
                report(AcquisitionSource::GithubRelease);
                download::part(part, 1, &mut budget, writer, cancel)
                    .await
                    .map_err(download_error)?;
            }
            Err(error) => return Err(download_error(error)),
        }
    }
    Ok(if used_fallback {
        AcquisitionSource::GithubRelease
    } else {
        AcquisitionSource::HuggingFace
    })
}

async fn work(
    control: &Path,
    profile: &Profile,
    request: Request,
    expected: &str,
    cancel: &CancellationToken,
    report: impl Fn(AcquisitionSource),
) -> Result<Option<AcquisitionSource>, AcquisitionFailure> {
    check(expected, cancel)?;
    let source = match &request {
        Request::Import { directory, .. } => Some(
            OpenedDirectory::open(Path::new(directory))
                .map_err(|_| AcquisitionFailure::ImportRefused)?,
        ),
        _ => None,
    };
    let creates = matches!(request, Request::Import { .. } | Request::Provision { .. });
    let Some(cache) = Cache::open(control, profile, creates).map_err(cache_error)? else {
        return Ok(None);
    };
    let _lock = cache.lock().map_err(cache_error)?;
    for index in 0..profile.assets.len() {
        check(expected, cancel)?;
        cache.remove(&staged_name(index)).map_err(cache_error)?;
    }
    if matches!(request, Request::Remove { .. }) {
        cache.clear_ready().map_err(cache_error)?;
        for item in &profile.assets {
            check(expected, cancel)?;
            cache.remove(&item.asset.name).map_err(cache_error)?;
        }
        return Ok(None);
    }
    let ready_source = cache.source().map_err(cache_error)?;
    let mut missing = Vec::new();
    for (index, item) in profile.assets.iter().enumerate() {
        check(expected, cancel)?;
        match cache.verify(&item.asset, cancel) {
            Ok(true) => {}
            Ok(false) => missing.push(index),
            Err(_) if cancel.is_cancelled() => return Err(AcquisitionFailure::Canceled),
            Err(_) => {
                cache.clear_ready().map_err(cache_error)?;
                return Err(AcquisitionFailure::Integrity);
            }
        }
    }
    if missing.is_empty() {
        if ready_source.is_none() {
            check(expected, cancel)?;
            cache
                .ready(AcquisitionSource::VerifiedCache)
                .map_err(cache_error)?;
        }
        return Ok(Some(
            ready_source.unwrap_or(AcquisitionSource::VerifiedCache),
        ));
    }
    cache.clear_ready().map_err(cache_error)?;
    if matches!(request, Request::Recover { .. }) {
        return Ok(None);
    }
    let bytes = missing.iter().try_fold(0_u64, |bytes, &index| {
        bytes
            .checked_add(profile.assets[index].asset.bytes)
            .ok_or(AcquisitionFailure::CacheRefused)
    })?;
    if bytes > profile.limits.peak_disk_bytes {
        return Err(AcquisitionFailure::StoragePressure);
    }
    cache.reserve(bytes).map_err(cache_error)?;
    let mut origin = if source.is_some() {
        AcquisitionSource::Import
    } else {
        AcquisitionSource::HuggingFace
    };
    report(origin);
    let mut remaining = bytes;
    for index in missing {
        check(expected, cancel)?;
        cache.reserve(remaining).map_err(cache_error)?;
        let item = &profile.assets[index];
        let stage = staged_name(index);
        let outcome = async {
            let mut writer = cache.create_stage(&stage).map_err(cache_error)?;
            if let Some(source) = &source {
                let file = source
                    .open_regular_file(OsStr::new(&item.asset.name))
                    .map_err(|_| AcquisitionFailure::ImportRefused)?;
                copy_pinned(file, &item.asset, &mut writer, cancel).map_err(|_| {
                    if cancel.is_cancelled() {
                        AcquisitionFailure::Canceled
                    } else {
                        AcquisitionFailure::Integrity
                    }
                })?;
            } else if retrieve(item, &mut writer, cancel, &report).await?
                == AcquisitionSource::GithubRelease
            {
                origin = AcquisitionSource::GithubRelease;
            }
            writer
                .sync_all()
                .map_err(|error| cache_error(error.into()))?;
            drop(writer);
            check(expected, cancel)?;
            cache
                .publish(&stage, &item.asset, cancel)
                .map_err(cache_error)
        }
        .await;
        if let Err(error) = outcome {
            cache.remove(&stage).map_err(cache_error)?;
            return Err(error);
        }
        remaining -= item.asset.bytes;
    }
    check(expected, cancel)?;
    cache.ready(origin).map_err(cache_error)?;
    Ok(Some(origin))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_mismatch_is_distinct_from_download_unavailability() {
        assert_eq!(
            download_error(Failure::Integrity(anyhow::anyhow!("digest differs"))),
            AcquisitionFailure::Integrity
        );
        assert_eq!(
            download_error(Failure::Source(anyhow::anyhow!("source unavailable"))),
            AcquisitionFailure::SourceUnavailable
        );
    }
}
