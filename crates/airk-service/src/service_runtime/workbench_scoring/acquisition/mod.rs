// SPDX-License-Identifier: Apache-2.0
//! One owner-authenticated scoring acquisition job at a time.

mod cache;

use airk_core::{
    agent_assist::settings::store,
    arbiter::{Asset, AssetRole},
    identity::Sha256Digest,
    workbench_scoring::{
        AcquisitionFailure, AcquisitionPhase, AcquisitionSource, AcquisitionStatus, Profile,
        Request, raw_digest,
    },
};
use airk_process::directory::OpenedDirectory;
use cache::{AssetFailure, Cache, copy_pinned, staged_name};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Seek, SeekFrom, Write},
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

impl State {
    fn reap_finished(&mut self) {
        let Some(active) = self
            .active
            .as_ref()
            .filter(|active| active.job.is_finished())
        else {
            return;
        };
        if let Some((digest, observed)) = &mut self.latest
            && *digest == active.digest
            && observed.phase == AcquisitionPhase::Running
        {
            *observed = status(
                AcquisitionPhase::Failed,
                observed.source,
                Some(AcquisitionFailure::CacheRefused),
            );
        }
        self.active.take();
    }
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
    pub(in crate::service_runtime) fn cancel_active(&self) {
        if let Ok(state) = self.state.lock()
            && let Some(active) = &state.active
        {
            active.cancel.cancel();
        }
    }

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
            let mut state = self.state.lock().ok()?;
            state.reap_finished();
            if let Some((last, observed)) = state.latest
                && last == digest
            {
                return Some(observed);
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
        permit: Option<tokio::sync::OwnedSemaphorePermit>,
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
        state.reap_finished();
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
            let _exclusive = permit;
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

pub(super) fn ready_model_path(
    control: &Path,
    profile: &Profile,
) -> Result<PathBuf, airk_core::workbench_scoring::ReadRefusal> {
    use airk_core::workbench_scoring::ReadRefusal;
    let cache = Cache::open(control, profile, false)
        .map_err(|_| ReadRefusal::Integrity)?
        .ok_or(ReadRefusal::ModelAbsent)?;
    cache
        .source()
        .map_err(|_| ReadRefusal::Integrity)?
        .ok_or(ReadRefusal::ModelAbsent)?;
    Ok(cache.path().to_owned())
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

fn asset_error(error: AssetFailure) -> AcquisitionFailure {
    match error {
        AssetFailure::Canceled => AcquisitionFailure::Canceled,
        AssetFailure::Integrity => AcquisitionFailure::Integrity,
        AssetFailure::Local(error) => cache_error(error),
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

fn import_asset(
    source: &OpenedDirectory,
    profile: &Profile,
    asset: &Asset,
    writer: &mut impl Write,
    cancel: &CancellationToken,
) -> Result<(), AcquisitionFailure> {
    let invalid = || {
        if cancel.is_cancelled() {
            AcquisitionFailure::Canceled
        } else {
            AcquisitionFailure::Integrity
        }
    };
    match source.open_regular_file(OsStr::new(&asset.name)) {
        Ok(file) => copy_pinned(file, asset, writer, cancel).map_err(asset_error),
        Err(error)
            if error.kind() == io::ErrorKind::NotFound && asset.role == AssetRole::Compiler =>
        {
            // INT-54 exports contain the upstream tokenizer and graph. The compiler
            // comes from the Rust recipe and must still match the embedded catalog.
            let tokenizer = profile
                .assets
                .iter()
                .map(|row| &row.asset)
                .find(|row| row.role == AssetRole::Tokenizer && row.bytes <= 64 << 20)
                .ok_or_else(invalid)?;
            let file = source
                .open_regular_file(OsStr::new(&tokenizer.name))
                .map_err(|_| AcquisitionFailure::ImportRefused)?;
            let mut bytes = Vec::new();
            copy_pinned(file, tokenizer, &mut bytes, cancel).map_err(asset_error)?;
            let compiler =
                airk_retrieval::arbiter::compiler::focus::workbench_compiler_profile(&bytes)
                    .map_err(|_| invalid())?;
            if cancel.is_cancelled()
                || compiler.len() as u64 != asset.bytes
                || raw_digest(&compiler) != asset.sha256
            {
                return Err(invalid());
            }
            writer
                .write_all(&compiler)
                .map_err(|error| cache_error(error.into()))
        }
        Err(_) => Err(AcquisitionFailure::ImportRefused),
    }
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
    let ready_source = cache.source_for_recovery().map_err(cache_error)?;
    let mut missing = Vec::new();
    for (index, item) in profile.assets.iter().enumerate() {
        check(expected, cancel)?;
        match cache.verify(&item.asset, cancel) {
            Ok(true) => {}
            Ok(false) => missing.push(index),
            Err(AssetFailure::Canceled) => return Err(AcquisitionFailure::Canceled),
            Err(error) => {
                cache.clear_ready().map_err(cache_error)?;
                return Err(asset_error(error));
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
                import_asset(source, profile, &item.asset, &mut writer, cancel)?;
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
                .publish(&stage, &item.asset.name, profile, cancel)
                .map_err(asset_error)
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
    #[ignore = "requires the two retained INT-54 exports on the qualification host"]
    fn int54_export_directories_supply_the_exact_import_roster() -> anyhow::Result<()> {
        use airk_core::workbench_scoring::ScoringAsset;
        use serde::Deserialize;

        #[derive(Deserialize)]
        struct Output {
            file: String,
            bytes: u64,
            sha256: Sha256Digest,
        }

        #[derive(Deserialize)]
        struct Export {
            outputs: Vec<Output>,
        }

        let fixtures: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../scoring_qualification/fixtures/resident.json"
        ))?;
        for (variable, receipt_pin) in [
            (
                "AIRK_WB_DUAL_EXPORT_CUDA",
                "bec87074c422283da0d16d0312e7a7afa2b12cb619ec352d52fd4b1ccc40c2b7",
            ),
            (
                "AIRK_WB_DUAL_EXPORT_WEBGPU",
                "f3057cbbb8444c8e6049762fecda6a57e80e7139accb296daba90c8c2a347c91",
            ),
        ] {
            let export = PathBuf::from(
                std::env::var_os(variable).ok_or_else(|| anyhow::anyhow!("missing {variable}"))?,
            );
            let receipt = std::fs::read(export.join("export-receipt.json"))?;
            assert_eq!(raw_digest(&receipt), receipt_pin.parse()?);
            let source = OpenedDirectory::open(&export)?;
            let mut profile: Profile =
                serde_json::from_value(fixtures["catalog"]["profiles"][0].clone())?;
            profile.assets = serde_json::from_slice::<Export>(&receipt)?
                .outputs
                .into_iter()
                .map(|entry| ScoringAsset {
                    asset: Asset {
                        role: match entry.file.as_str() {
                            "model.onnx" => AssetRole::Model,
                            "tokenizer.json" => AssetRole::Tokenizer,
                            "LICENSE" => AssetRole::Notice,
                            _ => AssetRole::ExternalWeights,
                        },
                        name: entry.file,
                        bytes: entry.bytes,
                        sha256: entry.sha256,
                    },
                    parts: Vec::new(),
                })
                .collect();
            let compiler = Asset {
                role: AssetRole::Compiler,
                name: "compiler.json".into(),
                bytes: 363,
                sha256: "6114c6de75200728f4b4ef9e77dc6730006811153724cdf676ad01b06adcb03e"
                    .parse()?,
            };
            assert_eq!(
                source
                    .open_regular_file(OsStr::new(&compiler.name))
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::NotFound
            );
            let cancel = CancellationToken::new();
            let mut emitted = Vec::new();
            assert_eq!(
                import_asset(&source, &profile, &compiler, &mut emitted, &cancel),
                Ok(())
            );
            assert_eq!(raw_digest(&emitted), compiler.sha256);
            let mut wrong = compiler.clone();
            wrong.sha256 = raw_digest(b"wrong compiler");
            assert_eq!(
                import_asset(&source, &profile, &wrong, &mut io::sink(), &cancel),
                Err(AcquisitionFailure::Integrity)
            );
            for row in &profile.assets {
                assert_eq!(
                    import_asset(&source, &profile, &row.asset, &mut io::sink(), &cancel),
                    Ok(()),
                    "{}",
                    row.asset.name
                );
            }
            cancel.cancel();
            assert_eq!(
                import_asset(&source, &profile, &compiler, &mut io::sink(), &cancel),
                Err(AcquisitionFailure::Canceled)
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn finished_panicked_worker_cannot_leave_running_after_a_reap() {
        let digest = raw_digest(b"offered model");
        let mut job =
            tokio::task::spawn_blocking(|| panic!("qualification fixture worker panicked"));
        let error = tokio::time::timeout(std::time::Duration::from_secs(5), &mut job)
            .await
            .expect("panicked fixture completed")
            .expect_err("worker panicked");
        assert!(error.is_panic());
        let mut state = State {
            active: Some(Active {
                digest,
                cancel: CancellationToken::new(),
                job,
            }),
            latest: Some((
                digest,
                status(
                    AcquisitionPhase::Running,
                    Some(AcquisitionSource::Import),
                    None,
                ),
            )),
            closing: false,
        };
        state.reap_finished();
        assert!(state.active.is_none());
        assert_eq!(
            state.latest,
            Some((
                digest,
                status(
                    AcquisitionPhase::Failed,
                    Some(AcquisitionSource::Import),
                    Some(AcquisitionFailure::CacheRefused),
                )
            ))
        );
        state.reap_finished();
        assert_eq!(state.latest.unwrap().1.phase, AcquisitionPhase::Failed);
    }

    #[test]
    fn publication_failures_keep_integrity_and_cancel_distinct() {
        assert_eq!(
            asset_error(AssetFailure::Integrity),
            AcquisitionFailure::Integrity
        );
        assert_eq!(
            asset_error(AssetFailure::Canceled),
            AcquisitionFailure::Canceled
        );
    }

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
