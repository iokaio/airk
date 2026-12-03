// SPDX-License-Identifier: Apache-2.0
//! Immutable owner-private records for skill publication and exact rollback.
use airk_ipc::endpoint;
use airk_process::directory::{ObjectIdentity, OpenedDirectory, identity};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub(super) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(super) fn object(file: &File) -> Result<String> {
    Ok(match identity(file)? {
        ObjectIdentity::Windows {
            volume_serial,
            file_id,
        } => format!("windows-{volume_serial:x}-{}", u128::from_be_bytes(file_id)),
        ObjectIdentity::Unix { device, inode } => format!("unix-{device:x}-{inode:x}"),
    })
}

pub(super) fn optional<T>(result: io::Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn nonce() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("Cannot allocate skill transaction ID"))?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

/// Retain every ancestor pin and create only missing verified child components.
pub(super) fn folder(path: &Path, create: bool) -> Result<Option<OpenedDirectory>> {
    if let Some(dir) = optional(OpenedDirectory::open(path))? {
        endpoint::require_protected_parent_handle(dir.as_file())?;
        return Ok(Some(dir));
    }
    if !create {
        return Ok(None);
    }
    let parent = folder(path.parent().context("Skill folder lacks a parent")?, true)?
        .context("Skill parent unavailable")?;
    let name = path.file_name().context("Invalid skill folder name")?;
    Ok(Some(match endpoint::create_root_at(&parent, name) {
        Ok(dir) => dir,
        Err(error) => {
            let dir = parent.open_child(name).map_err(|_| error)?;
            endpoint::require_protected_parent_handle(dir.as_file())?;
            dir
        }
    }))
}

pub(super) fn anchor(mut path: &Path) -> Result<String> {
    loop {
        if let Some(dir) = folder(path, false)? {
            return object(dir.as_file());
        }
        path = path
            .parent()
            .context("Cannot verify the skill home's ancestor")?;
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Image {
    pub object: String,
    pub sha256: String,
    pub release: String,
    pub bytes: String,
}

impl Image {
    pub fn capture(file: &File, bytes: String, release: String) -> Result<Self> {
        Ok(Self {
            object: object(file)?,
            sha256: digest(bytes.as_bytes()),
            release,
            bytes,
        })
    }

    pub fn same(&self, file: &File, bytes: &str) -> Result<bool> {
        Ok(self.object == object(file)?
            && self.bytes == bytes
            && self.sha256 == digest(bytes.as_bytes()))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    pub schema: String,
    pub sequence: u32,
    pub target: String,
    pub directory: String,
    pub transaction: String,
    pub previous: Option<Image>,
    pub installed: Option<Image>,
    pub retained: Option<String>,
}

pub(super) struct Journal {
    pub records: Vec<Receipt>,
    pub dir: Option<OpenedDirectory>,
    pub path: PathBuf,
    _lock: Option<File>,
}

pub(super) fn read_text(mut file: &File, limit: u64) -> Result<String> {
    ensure!(
        file.metadata()?.len() <= limit,
        "Skill file exceeds the inspection limit"
    );
    let mut bytes = String::new();
    Read::by_ref(&mut file)
        .take(limit + 1)
        .read_to_string(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit && bytes.len() as u64 == file.metadata()?.len(),
        "Skill file changed while being read"
    );
    Ok(bytes)
}

impl Journal {
    pub fn open(state: &Path, target: &Path, writing: bool) -> Result<Self> {
        let owner = OpenedDirectory::open(state)?;
        endpoint::require_private_directory_handle(owner.as_file())?;
        let name = target.to_str().context("Non-UTF-8 skill target")?;
        let key = if cfg!(windows) {
            name.to_lowercase()
        } else {
            name.to_owned()
        };
        let path = state
            .join("agent-skill-receipts-v1")
            .join(digest(key.as_bytes()));
        let dir = folder(&path, writing)?;
        let mut records = Vec::new();
        let mut lock = None;
        if let Some(dir) = &dir {
            endpoint::require_private_directory_handle(dir.as_file())?;
            if writing {
                let name = OsStr::new("writer.lock");
                let file = match optional(dir.open_regular_file(name))? {
                    Some(file) => file,
                    None => endpoint::create_private_file_at(dir, name)?,
                };
                endpoint::require_private_metadata_handle(&file)?;
                file.try_lock()
                    .context("Another skill operation is in progress")?;
                lock = Some(file);
            }
            for index in 1..=1024 {
                let key = format!("receipt-{index:04}.json");
                let Some(file) = optional(dir.open_regular_file(OsStr::new(&key)))? else {
                    break;
                };
                endpoint::require_private_metadata_handle(&file)?;
                let record: Receipt = serde_json::from_str(&read_text(&file, 32 * 1024)?)?;
                ensure!(
                    record.schema == "airk.agent-skill-receipt/1"
                        && record.sequence == index
                        && record.target == name
                        && record.transaction.len() == 32
                        && record.transaction.bytes().all(|b| b.is_ascii_hexdigit()),
                    "Skill receipt identity mismatch"
                );
                for image in record.previous.iter().chain(record.installed.iter()) {
                    ensure!(
                        image.sha256 == digest(image.bytes.as_bytes()) && image.bytes.len() <= 8192,
                        "Invalid skill receipt image"
                    );
                }
                ensure!(
                    record
                        .retained
                        .as_ref()
                        .is_none_or(|n| n == &format!(".airk-removed-{}", record.transaction)),
                    "Invalid retained skill name"
                );
                records.push(record);
            }
            ensure!(
                !writing || records.len() < 1024,
                "Skill receipt history is full"
            );
        }
        Ok(Self {
            records,
            dir,
            path,
            _lock: lock,
        })
    }

    pub fn append(&self, receipt: &Receipt) -> Result<()> {
        let dir = self
            .dir
            .as_ref()
            .context("Unavailable skill receipt directory")?;
        ensure!(self._lock.is_some(), "Skill journal is read-only");
        let tmp = format!(".pending-{}", receipt.transaction);
        let name = format!("receipt-{:04}.json", receipt.sequence);
        let mut file = endpoint::create_private_file_at(dir, OsStr::new(&tmp))?;
        file.write_all(&serde_json::to_vec(receipt)?)?;
        file.sync_all()?;
        drop(file);
        dir.publish_file(OsStr::new(&tmp), OsStr::new(&name), false)?;
        dir.sync_all()?;
        Ok(())
    }
}
