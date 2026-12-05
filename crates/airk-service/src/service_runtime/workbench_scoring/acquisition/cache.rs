// SPDX-License-Identifier: Apache-2.0
//! Rooted storage for explicit Workbench model acquisition.

use airk_core::{
    identity::Sha256Digest,
    workbench_scoring::{AcquisitionSource, Asset, Profile},
};
use airk_ipc::{endpoint, private_record};
use airk_process::directory::{OpenedDirectory, validate_child_name};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;

const ROOT: &str = "workbench-scoring-v1";
const READY: &str = "ready.json";
const WRITER: &str = "writer.lock";
const LIMIT: usize = 4096;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Ready {
    profile: Sha256Digest,
    source: AcquisitionSource,
}

#[derive(Debug)]
pub(super) enum AssetFailure {
    Canceled,
    Integrity,
    Local(anyhow::Error),
}

impl From<io::Error> for AssetFailure {
    fn from(error: io::Error) -> Self {
        Self::Local(error.into())
    }
}

pub(super) struct Cache {
    directory: OpenedDirectory,
    path: PathBuf,
    digest: Sha256Digest,
}

fn child(parent: &OpenedDirectory, name: &OsStr, create: bool) -> Result<Option<OpenedDirectory>> {
    let directory = match parent.open_child(name) {
        Ok(directory) => directory,
        Err(error) if error.kind() == io::ErrorKind::NotFound && create => {
            endpoint::create_root_at(parent, name)?
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    endpoint::require_private_directory_handle(directory.as_file())?;
    Ok(Some(directory))
}

pub(super) fn staged_name(index: usize) -> String {
    format!(".part-{index}")
}

impl Cache {
    pub(super) fn open(control: &Path, profile: &Profile, create: bool) -> Result<Option<Self>> {
        let digest = profile.digest()?;
        let mut names = std::collections::BTreeSet::new();
        for row in &profile.assets {
            validate_child_name(OsStr::new(&row.asset.name))?;
            ensure!(
                names.insert(row.asset.name.to_ascii_lowercase())
                    && !row.asset.name.starts_with('.')
                    && !row.asset.name.eq_ignore_ascii_case(READY)
                    && !row.asset.name.eq_ignore_ascii_case(WRITER),
                "scoring asset collides with acquisition metadata"
            );
        }
        let control_directory = OpenedDirectory::open(control)?;
        let Some(parent) = child(&control_directory, OsStr::new(ROOT), create)? else {
            return Ok(None);
        };
        let name = digest.to_string();
        Ok(
            child(&parent, OsStr::new(&name), create)?.map(|directory| Self {
                directory,
                path: control.join(ROOT).join(name),
                digest,
            }),
        )
    }

    pub(super) fn lock(&self) -> Result<private_record::PrivateLock> {
        private_record::lock_at(&self.directory, WRITER, "workbench scoring cache busy")
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn reserve(&self, bytes: u64) -> Result<()> {
        airk_store::capacity::probe(&self.path)?.require_growth(bytes)
    }

    pub(super) fn source(&self) -> Result<Option<AcquisitionSource>> {
        let Some(raw) = private_record::read_private_at(&self.directory, READY, LIMIT)? else {
            return Ok(None);
        };
        let ready: Ready = serde_json::from_slice(&raw)?;
        ensure!(
            ready.profile == self.digest,
            "scoring cache receipt identity differs"
        );
        Ok(Some(ready.source))
    }

    pub(super) fn source_for_recovery(&self) -> Result<Option<AcquisitionSource>> {
        match self.source() {
            Ok(source) => Ok(source),
            Err(_) => {
                // A corrupt private marker is disposable. Root custody and private
                // metadata still have to pass the same checks as any cache removal.
                self.clear_ready()?;
                Ok(None)
            }
        }
    }

    pub(super) fn clear_ready(&self) -> Result<()> {
        self.remove(READY)
    }

    pub(super) fn ready(&self, source: AcquisitionSource) -> Result<()> {
        private_record::write_private_at(
            &self.directory,
            READY,
            &serde_json::to_vec(&Ready {
                profile: self.digest,
                source,
            })?,
            LIMIT,
            false,
        )
    }

    fn open_asset(&self, name: &str) -> Result<Option<File>> {
        let file = match self.directory.open_regular_file(OsStr::new(name)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        endpoint::require_private_metadata_handle(&file)?;
        Ok(Some(file))
    }

    pub(super) fn verify(
        &self,
        asset: &Asset,
        cancel: &CancellationToken,
    ) -> Result<bool, AssetFailure> {
        let Some(file) = self.open_asset(&asset.name).map_err(AssetFailure::Local)? else {
            return Ok(false);
        };
        verify_file(file, asset, cancel)?;
        Ok(true)
    }

    pub(super) fn create_stage(&self, stage: &str) -> Result<File> {
        endpoint::create_private_file_at(&self.directory, OsStr::new(stage))
    }

    pub(super) fn remove(&self, name: &str) -> Result<()> {
        #[cfg(windows)]
        {
            let removed = self
                .directory
                .remove_file_if(OsStr::new(name), |file, proof| {
                    endpoint::require_private_pending_metadata_handle(file, proof)
                        .map_err(|error| io::Error::other(error.to_string()))?;
                    Ok(true)
                });
            match removed {
                Ok(_) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error.into()),
            }
        }
        #[cfg(unix)]
        {
            if self.open_asset(name)?.is_some() {
                self.directory.unlink_file(OsStr::new(name))?;
            }
            Ok(())
        }
    }

    pub(super) fn publish(
        &self,
        stage: &str,
        name: &str,
        profile: &Profile,
        cancel: &CancellationToken,
    ) -> Result<(), AssetFailure> {
        let asset = &profile
            .asset(name)
            .map_err(|_| AssetFailure::Integrity)?
            .asset;
        let file = self
            .open_asset(stage)
            .and_then(|file| file.context("staged scoring asset missing"))
            .map_err(AssetFailure::Local)?;
        verify_file(file, asset, cancel)?;
        if cancel.is_cancelled() {
            return Err(AssetFailure::Canceled);
        }
        self.directory
            .publish_file(OsStr::new(stage), OsStr::new(&asset.name), false)
            .map_err(AssetFailure::Local)?;
        Ok(())
    }
}

pub(super) fn copy_pinned(
    file: File,
    asset: &Asset,
    writer: &mut impl Write,
    cancel: &CancellationToken,
) -> Result<(), AssetFailure> {
    if cancel.is_cancelled() {
        return Err(AssetFailure::Canceled);
    }
    if file.metadata()?.len() != asset.bytes {
        return Err(AssetFailure::Integrity);
    }
    let mut reader = file.take(asset.bytes + 1);
    let mut digest = Sha256::new();
    let mut total = 0_u64;
    let mut buffer = [0; 64 * 1024];
    loop {
        if cancel.is_cancelled() {
            return Err(AssetFailure::Canceled);
        }
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > asset.bytes {
            return Err(AssetFailure::Integrity);
        }
        digest.update(&buffer[..count]);
        writer.write_all(&buffer[..count])?;
    }
    if cancel.is_cancelled() {
        return Err(AssetFailure::Canceled);
    }
    if total != asset.bytes || Sha256Digest::from_bytes(digest.finalize().into()) != asset.sha256 {
        return Err(AssetFailure::Integrity);
    }
    Ok(())
}

fn verify_file(file: File, asset: &Asset, cancel: &CancellationToken) -> Result<(), AssetFailure> {
    copy_pinned(file, asset, &mut io::sink(), cancel)
}
#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::workbench_scoring::{AssetRole, raw_digest};
    use std::io::{Seek, SeekFrom};

    #[test]
    fn verified_assets_and_the_ready_marker_have_separate_visibility() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("private-scoring");
        endpoint::prepare_root(&path)?;
        let path = path.canonicalize()?;
        let cache = Cache {
            directory: OpenedDirectory::open(&path)?,
            path,
            digest: raw_digest(b"fixture profile"),
        };
        let _lock = cache.lock()?;
        let pin = Asset {
            name: "model.onnx".into(),
            role: AssetRole::Model,
            bytes: 6,
            sha256: raw_digest(b"pinned"),
        };
        let cancel = CancellationToken::new();
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../scoring_qualification/fixtures/resident.json"
        ))?;
        let mut profile: Profile =
            serde_json::from_value(fixture["catalog"]["profiles"][0].clone())?;
        profile.assets = vec![airk_core::workbench_scoring::ScoringAsset {
            asset: pin.clone(),
            parts: Vec::new(),
        }];
        let stage = staged_name(0);
        let mut incoming = cache.create_stage(&stage)?;
        incoming.write_all(b"short")?;
        incoming.sync_all()?;
        drop(incoming);
        assert!(matches!(
            cache.publish(&stage, &pin.name, &profile, &cancel),
            Err(AssetFailure::Integrity)
        ));
        cache.remove(&stage)?;
        let mut incoming = cache.create_stage(&stage)?;
        incoming.write_all(b"edited")?;
        incoming.sync_all()?;
        drop(incoming);
        assert!(matches!(
            cache.publish(&stage, &pin.name, &profile, &cancel),
            Err(AssetFailure::Integrity)
        ));
        assert_eq!(cache.verify(&pin, &cancel).ok(), Some(false));
        assert_eq!(cache.source()?, None);
        cache.remove(&stage)?;

        let mut incoming = cache.create_stage(&stage)?;
        incoming.write_all(b"pinned")?;
        incoming.sync_all()?;
        drop(incoming);
        assert!(matches!(
            cache.publish(&stage, "unknown.onnx", &profile, &cancel),
            Err(AssetFailure::Integrity)
        ));
        let canceled = CancellationToken::new();
        canceled.cancel();
        assert!(matches!(
            cache.publish(&stage, &pin.name, &profile, &canceled),
            Err(AssetFailure::Canceled)
        ));
        assert_eq!(cache.verify(&pin, &cancel).ok(), Some(false));
        cache
            .publish(&stage, &pin.name, &profile, &cancel)
            .expect("pinned stage publishes");
        assert_eq!(cache.verify(&pin, &cancel).ok(), Some(true));
        assert_eq!(cache.source()?, None);
        cache.ready(AcquisitionSource::GithubRelease)?;
        assert_eq!(cache.source()?, Some(AcquisitionSource::GithubRelease));
        private_record::write_private_at(&cache.directory, READY, b"{", LIMIT, true)?;
        assert!(cache.source().is_err());
        assert_eq!(cache.source_for_recovery()?, None);
        assert_eq!(cache.verify(&pin, &cancel).ok(), Some(true));
        cache.ready(AcquisitionSource::VerifiedCache)?;
        assert_eq!(cache.source()?, Some(AcquisitionSource::VerifiedCache));
        cache.clear_ready()?;
        cache.remove(&pin.name)?;
        assert_eq!(cache.source()?, None);
        assert_eq!(cache.verify(&pin, &cancel).ok(), Some(false));
        Ok(())
    }

    #[test]
    fn acquisition_authenticates_complete_bytes_before_publication() -> Result<()> {
        let asset = Asset {
            name: "model.onnx".into(),
            role: AssetRole::Model,
            bytes: 6,
            sha256: raw_digest(b"pinned"),
        };
        let cancellation = CancellationToken::new();
        for (bytes, accepted) in [
            (b"pinned".as_slice(), true),
            (b"edited".as_slice(), false),
            (b"short".as_slice(), false),
        ] {
            let mut local = tempfile::tempfile()?;
            local.write_all(bytes)?;
            local.seek(SeekFrom::Start(0))?;
            let mut written = Vec::new();
            assert_eq!(
                copy_pinned(local, &asset, &mut written, &cancellation).is_ok(),
                accepted
            );
            if accepted {
                assert_eq!(written, b"pinned");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod stream_tests;
